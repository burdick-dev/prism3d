use prism3d_contracts::storage::objects_v1::{ByteStream, Operation};

use super::*;

mod media;

const AVI: &[u8] = b"RIFF....AVI ";
const MP4: &[u8] = b"\0\0\0\x18ftypisom";
const WAV: &[u8] = b"RIFF....WAVEfmt ";

// Short reads are normal, including in the middle of the MP4 signature.
struct ShortReads(std::io::Cursor<Vec<u8>>);

impl ByteStream for ShortReads {
    fn read<'a>(&'a mut self, buffer: &'a mut [u8]) -> Operation<'a, usize> {
        Box::pin(async move {
            let n = if self.0.position() == 0 { 5 } else { 8192 };
            let limit = n.min(buffer.len());
            Ok(std::io::Read::read(&mut self.0, &mut buffer[..limit]).unwrap())
        })
    }
}

fn saved(bytes: Vec<u8>) -> Source {
    let size = bytes.len();
    let stream = ShortReads(std::io::Cursor::new(bytes));
    Source::Saved(ClipReader::new(Box::new(stream), size).unwrap())
}

#[tokio::test]
async fn short_reads_across_chunks_preserve_the_entire_edit_input() {
    let mut original = MP4.to_vec();
    original.extend((0..=255).cycle().take(1024 * 1024 + 37));
    let movie = job()
        .render(saved(original.clone()), Some(edit()))
        .await
        .unwrap();
    assert_eq!(movie.bytes.len(), original.len());
    assert!(movie.bytes == original);
}

#[tokio::test]
async fn a_longer_stream_cannot_be_silently_trimmed_to_the_claimed_size() {
    let stream = ShortReads(std::io::Cursor::new([MP4, b"extra"].concat()));
    let reader = ClipReader::new(Box::new(stream), MP4.len()).unwrap();
    assert!(matches!(
        job().render(Source::Saved(reader), Some(edit())).await,
        Err(FAILED)
    ));
}

#[tokio::test]
async fn a_truncated_edit_source_cannot_be_encoded_as_a_shorter_movie() {
    // The fixture accepts a valid-looking prefix. The reader must reject it
    // even when a complete first chunk has already reached the workspace.
    let mut bytes = MP4.to_vec();
    bytes.resize(512 * 1024 + 7, 0x5a);
    let expected = bytes.len() + 1;
    let stream = ShortReads(std::io::Cursor::new(bytes));
    let reader = ClipReader::new(Box::new(stream), expected).unwrap();
    let job = job();
    assert!(matches!(
        job.render(Source::Saved(reader), Some(edit())).await,
        Err(FAILED)
    ));
    assert!(!job.dir.path().join("movie.mp4").exists());
}

#[test]
fn the_encoder_refuses_empty_and_oversized_retained_inputs_before_reading() {
    for length in [0, 128 * 1024 * 1024 + 1] {
        let stream = ShortReads(std::io::Cursor::new(Vec::new()));
        assert!(matches!(
            ClipReader::new(Box::new(stream), length),
            Err(StorageError::Unverified)
        ));
    }
}

// Exercise real child pipes, file lifetimes and exit statuses without needing
// the codecs on every CI runner. media.rs checks the actual movies as well.
fn fixture(name: &str) -> Command {
    let mut command = Command::new("python3");
    command.args([
        "-c",
        r#"
import pathlib, sys
tool, *args = sys.argv[1:]
def arg(key):
    return args[args.index(key) + 1]
if tool == "ffprobe":
    video = pathlib.Path(arg("-i")).read_bytes()
    if video.endswith(b"binary"):
        sys.stdout.buffer.write(b"\xff\n")
        sys.exit()
    print("audio" if video.endswith(b"audio") else "video")
    print("86401" if video.endswith(b"long") else "2.125")
else:
    source = arg("-i")
    video = sys.stdin.buffer.read() if source == "pipe:0" else pathlib.Path(source).read_bytes()
    if video.endswith(b"broken"):
        sys.exit("private file name")
    with open(args[-1], "wb") as movie:
        movie.write(video)
        if video.endswith(b"large"):
            movie.truncate(int(arg("-fs")))
    print("out_time_us=1000000")
    print("progress=end")
"#,
        name,
    ]);
    command
}

fn job() -> Job {
    Job {
        dir: workspace().unwrap(),
        progress: watch::channel(0).0,
        tool: fixture,
    }
}

fn edit() -> Edit {
    Edit {
        start: 0.25,
        end: 2.125,
        speed: 1.5,
        music: None,
        volume: 35,
    }
}

fn layers(rotation: i16, images: Vec<Vec<u8>>) -> Source {
    let (sender, frames) = mpsc::channel(images.len().max(1));
    for image in images {
        sender.try_send(image).unwrap();
    }
    Source::Layers { frames, rotation }
}

fn args(command: &Command) -> Vec<&str> {
    command
        .as_std()
        .get_args()
        .map(|arg| arg.to_str().unwrap())
        .collect()
}

/// The audio stream an edit maps and the filter on it, as each flag with its value.
fn audio<'a>(args: &[&'a str]) -> Vec<[&'a str; 2]> {
    args.windows(2)
        .filter(|pair| pair[0] == "-af" || (pair[0] == "-map" && pair[1] != "0:V:0"))
        .map(|pair| [pair[0], pair[1]])
        .collect()
}

#[tokio::test]
async fn layer_order_is_preserved_and_the_workspace_is_private_to_the_job() {
    let first = b"\xff\xd8first\xff\xd9".to_vec();
    let last = b"\xff\xd8last\xff\xd9".to_vec();
    let source = layers(90, vec![first.clone(), last.clone()]);
    let job = job();
    let path = job.dir.path().to_owned();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(path.metadata().unwrap().permissions().mode() & 0o077, 0);
    }
    let movie = job.render(source, None).await.unwrap();
    assert_eq!(movie.bytes, [first, last].concat());
    assert_eq!(movie.duration, 2.125);
    assert_eq!(*job.progress.borrow(), 100);
    drop(job);
    assert!(!path.exists());
}

#[tokio::test]
async fn cancelling_a_wait_for_the_next_layer_closes_the_receiver_and_removes_the_workspace() {
    let job = job();
    let path = job.dir.path().to_owned();
    let (sender, frames) = mpsc::channel(1);
    let mut progress = job.progress.subscribe();
    let task = tokio::spawn(async move {
        job.render(
            Source::Layers {
                frames,
                rotation: 0,
            },
            None,
        )
        .await
    });
    progress.wait_for(|&percent| percent >= 5).await.unwrap();
    task.abort();
    assert!(matches!(task.await, Err(error) if error.is_cancelled()));
    assert!(sender.is_closed());
    assert!(!path.exists());
}

#[tokio::test]
async fn invalid_frames_rotation_and_unsupported_containers_are_not_movies() {
    for source in [
        layers(0, Vec::new()),
        layers(90, vec![b"\xff\xd8truncated".to_vec()]),
        layers(45, Vec::new()),
        Source::Native(b"#EXTM3U\nfile:///etc/passwd".to_vec()),
        Source::Native([AVI, b"audio"].concat()),
        Source::Native([MP4, b"long"].concat()),
        Source::Native([AVI, b"binary"].concat()),
    ] {
        assert!(matches!(job().render(source, None).await, Err(INVALID)));
    }
    assert!(matches!(
        encode(saved(AVI.to_vec()), Some(edit()), watch::channel(0).0).await,
        Err(INVALID_EDIT)
    ));
}

#[tokio::test]
async fn a_tool_that_cannot_be_started_fails_the_job_without_a_movie() {
    let job = Job {
        tool: |name| Command::new(format!("/nonexistent/{name}")),
        ..job()
    };
    let source = Source::Native(AVI.to_vec());
    assert!(matches!(job.render(source, None).await, Err(error) if error == FAILED));
    assert!(*job.progress.borrow() < 100);
}

#[tokio::test]
async fn transcodes_are_rechecked_even_if_the_process_stops_successfully_at_its_size_limit() {
    for (suffix, reason) in [("broken", FAILED), ("large", TOO_LARGE)] {
        let source = Source::Native([AVI, suffix.as_bytes()].concat());
        let job = job();
        assert!(matches!(job.render(source, None).await, Err(error) if error == reason));
        assert!(*job.progress.borrow() < 100);
    }
    for video in [AVI, MP4] {
        let movie = job()
            .render(Source::Native(video.to_vec()), None)
            .await
            .unwrap();
        assert_eq!(movie.bytes, video);
    }
}

#[tokio::test]
async fn edits_must_fit_both_the_probed_source_and_the_output_clock() {
    let job = job();
    for edit in [
        Edit {
            start: -1.0,
            ..edit()
        },
        Edit {
            start: 2.125,
            ..edit()
        },
        Edit {
            end: 2.126,
            ..edit()
        },
        Edit {
            end: f64::NAN,
            ..edit()
        },
        Edit {
            speed: 3.0,
            ..edit()
        },
        Edit {
            volume: 101,
            ..edit()
        },
        Edit {
            volume: -256,
            ..edit()
        },
        Edit {
            volume: 256,
            ..edit()
        },
    ] {
        assert_eq!(
            job.edit(&mut fixture("ffmpeg"), edit, 2.125).await,
            Err(INVALID_EDIT)
        );
    }
    let slow = Edit {
        end: MAX_SECONDS,
        speed: 0.5,
        ..edit()
    };
    assert_eq!(
        job.edit(&mut fixture("ffmpeg"), slow, MAX_SECONDS).await,
        Err(INVALID_EDIT)
    );
    for bytes in [b"#EXTM3U".to_vec(), vec![0; MAX_MUSIC + 1]] {
        let edit = Edit {
            music: Some(bytes),
            ..edit()
        };
        assert_eq!(
            job.edit(&mut fixture("ffmpeg"), edit, 2.125).await,
            Err(INVALID_MUSIC)
        );
    }
}

#[tokio::test]
async fn an_edit_selects_only_the_uploaded_track_or_retimes_the_existing_track() {
    for music in [None, Some(WAV.to_vec())] {
        let job = job();
        let mut command = Command::new("ffmpeg");
        let edit = Edit {
            music: music.clone(),
            ..edit()
        };
        let seconds = job.edit(&mut command, edit, 2.125).await.unwrap();
        assert_eq!(seconds, 1.25);
        let args = args(&command);
        assert!(args.windows(2).any(|pair| pair == ["-ss", "0.250000"]));
        assert!(args.windows(2).any(|pair| pair == ["-t", "1.250000"]));
        if let Some(music) = music {
            assert_eq!(fs::read(job.dir.path().join("music")).await.unwrap(), music);
            assert_eq!(audio(&args), [["-map", "1:a:0"], ["-af", "volume=0.35"]]);
        } else {
            assert_eq!(audio(&args), [["-map", "0:a:0?"], ["-af", "atempo=1.5"]]);
        }
    }
    let edit = Edit {
        speed: 4.0,
        ..edit()
    };
    let movie = job().render(saved(MP4.to_vec()), Some(edit)).await.unwrap();
    // The returned duration comes from the output, not the planned trim.
    assert_eq!(movie.duration, 2.125);
}

#[test]
fn each_input_is_pinned_to_one_format_and_transport() {
    for format in ["mjpeg", "mov", "avi", "mp3", "wav"] {
        let mut command = Command::new("ffmpeg");
        ffmpeg::input(&mut command, format, "input");
        let args = args(&command);
        let protocol = if format == "mjpeg" { "pipe" } else { "file" };
        assert!(
            args.windows(2)
                .any(|pair| pair == ["-protocol_whitelist", protocol])
        );
        assert!(
            args.windows(2)
                .any(|pair| pair == ["-format_whitelist", format])
        );
        assert!(args.windows(2).any(|pair| pair == ["-f", format]));
        if format == "mov" {
            assert!(args.windows(2).any(|pair| pair == ["-enable_drefs", "0"]));
            assert!(
                args.windows(2)
                    .any(|pair| pair == ["-use_absolute_path", "0"])
            );
        }
    }
}

#[test]
fn the_same_camera_rotation_is_applied_after_padding_every_layer() {
    for (rotation, suffix) in [
        (0, "setsar=1"),
        (90, "transpose=clock"),
        (180, "hflip,vflip"),
        (270, "transpose=cclock"),
    ] {
        let mut command = Command::new("ffmpeg");
        ffmpeg::layers(&mut command, rotation).unwrap();
        let args = args(&command);
        assert!(args.windows(2).any(|pair| pair == ["-framerate", "24"]));
        assert!(args.last().unwrap().ends_with(suffix));
    }
}

#[tokio::test]
async fn timestamps_are_monotonic_and_cannot_report_success_before_validation() {
    let (progress, receiver) = watch::channel(5);
    let output = b"frame=0\nout_time_us=N/A\nout_time_us=1000000\nout_time_us=0\n";
    track(&output[..], Some(2.0), &progress).await.unwrap();
    assert_eq!(*receiver.borrow(), 50);
    track(&output[..], Some(0.5), &progress).await.unwrap();
    assert_eq!(*receiver.borrow(), 95);
}
