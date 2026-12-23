//! Exercise installed codecs with generated media, never a camera or a recording.

use std::path::Path;

use super::*;

fn installed() -> bool {
    ["ffmpeg", "ffprobe"].iter().all(|name| {
        std::process::Command::new(name)
            .arg("-version")
            .output()
            .is_ok_and(|output| output.status.success())
    })
}

async fn run(dir: &Path, tool: &str, args: &[&str]) -> Vec<u8> {
    let output = Command::new(tool)
        .current_dir(dir)
        .args(["-loglevel", "error"])
        .args(args)
        .kill_on_drop(true)
        .output()
        .await
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    output.stdout
}

async fn movie(source: Source, edit: Option<Edit>) -> Movie {
    let (progress, receiver) = watch::channel(0);
    let movie = encode(source, edit, progress).await.unwrap();
    assert_eq!(*receiver.borrow(), 100);
    let offset = |tag| {
        movie
            .bytes
            .windows(4)
            .position(|window| window == tag)
            .unwrap()
    };
    assert!(offset(b"moov") < offset(b"mdat"), "not a fast-start movie");
    movie
}

fn jpeg(width: u16, height: u16, value: u8) -> Vec<u8> {
    let pixels = vec![value; usize::from(width) * usize::from(height)];
    let mut bytes = Vec::new();
    jpeg_encoder::Encoder::new(&mut bytes, 90)
        .encode(&pixels, width, height, jpeg_encoder::ColorType::Luma)
        .unwrap();
    bytes
}

#[tokio::test]
async fn mixed_camera_sizes_keep_every_frame_in_order_at_24_fps() {
    if !installed() {
        return;
    }
    let images = [jpeg(40, 60, 0), jpeg(60, 40, 255)];
    let frames = images.into_iter().cycle().take(24).collect();
    let movie = movie(layers(90, frames), None).await;
    assert!((movie.duration - 1.0).abs() < 0.001);
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("layers.mp4"), movie.bytes)
        .await
        .unwrap();
    let info = run(
        dir.path(),
        "ffprobe",
        &[
            "-show_entries",
            "stream=codec_name,width,height,avg_frame_rate,nb_frames",
            "-of",
            "csv=p=0",
            "layers.mp4",
        ],
    )
    .await;
    assert_eq!(
        String::from_utf8(info).unwrap().trim(),
        "h264,720,1280,24/1,24"
    );
    let luma = run(
        dir.path(),
        "ffmpeg",
        &[
            "-threads",
            "1",
            "-i",
            "layers.mp4",
            "-vf",
            "scale=1:1",
            "-pix_fmt",
            "gray",
            "-f",
            "rawvideo",
            "pipe:1",
        ],
    )
    .await;
    assert_eq!(luma.len(), 24);
    assert!(
        luma.as_chunks::<2>()
            .0
            .iter()
            .all(|pair| pair[0] < 30 && pair[1] > 150)
    );
}

async fn peak(dir: &Path, bytes: &[u8]) -> u16 {
    fs::write(dir.join("edited.mp4"), bytes).await.unwrap();
    let pcm = run(
        dir,
        "ffmpeg",
        &[
            "-i",
            "edited.mp4",
            "-map",
            "0:a:0",
            "-ac",
            "1",
            "-f",
            "s16le",
            "pipe:1",
        ],
    )
    .await;
    pcm.as_chunks::<2>()
        .0
        .iter()
        .map(|sample| i16::from_le_bytes([sample[0], sample[1]]).unsigned_abs())
        .max()
        .unwrap()
}

#[tokio::test]
async fn native_movies_can_be_trimmed_scored_retimed_and_muted() {
    if !installed() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path();
    run(
        dir,
        "ffmpeg",
        &[
            "-f",
            "lavfi",
            "-i",
            "testsrc2=rate=24:size=160x90",
            "-t",
            "2",
            "-threads",
            "1",
            "-c:v",
            "mjpeg",
            "native.avi",
        ],
    )
    .await;
    let avi = fs::read(dir.join("native.avi")).await.unwrap();
    let native = movie(Source::Native(avi), None).await;
    let normalized = movie(Source::Native(native.bytes), None).await;
    assert!((normalized.duration - 2.0).abs() < 0.01);
    let mut video = normalized.bytes;
    for (file, volume) in [("tone.wav", 50), ("tone.mp3", 0)] {
        run(
            dir,
            "ffmpeg",
            &["-f", "lavfi", "-i", "sine", "-t", "0.2", file],
        )
        .await;
        let edit = Edit {
            start: 0.5,
            end: 1.5,
            speed: 0.5,
            music: Some(fs::read(dir.join(file)).await.unwrap()),
            volume,
        };
        let scored = movie(Source::Saved(video), Some(edit)).await;
        assert!((scored.duration - 2.0).abs() < 0.05);
        video = scored.bytes;
        if volume == 0 {
            assert_eq!(peak(dir, &video).await, 0);
            continue;
        }
        assert!(peak(dir, &video).await > 500);
        for speed in [1.0, 1.5, 2.0, 4.0] {
            let edit = Edit {
                start: 0.25,
                end: 1.25,
                speed,
                music: None,
                volume: 0,
            };
            let retimed = movie(Source::Saved(video.clone()), Some(edit)).await;
            assert!((retimed.duration - 1.0 / speed).abs() < 0.05);
            assert!(peak(dir, &retimed.bytes).await > 500);
        }
    }
}
