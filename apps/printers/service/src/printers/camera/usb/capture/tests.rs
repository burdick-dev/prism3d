use tokio::io::AsyncWriteExt;
use tokio::time::timeout;

use super::*;
use crate::printers::camera::queue::Read;

fn jpeg(luma: u8) -> Vec<u8> {
    let mut bytes = Vec::new();
    jpeg_encoder::Encoder::new(&mut bytes, 85)
        .encode(&[luma; 64], 8, 8, jpeg_encoder::ColorType::Luma)
        .unwrap();
    bytes
}

#[test]
fn only_the_selected_input_is_opened() {
    let camera = ffmpeg(Some(Path::new("/dev/video42")));
    let pattern = ffmpeg(None);
    for (command, source) in [
        (camera, &["-f", "v4l2", "-i", "/dev/video42"][..]),
        (
            pattern,
            &["-re", "-f", "lavfi", "-i", "testsrc2=size=640x360:rate=12"][..],
        ),
    ] {
        let command = command.as_std();
        assert_eq!(command.get_program(), "/usr/bin/ffmpeg");
        let args: Vec<_> = command
            .get_args()
            .map(|arg| arg.to_str().unwrap())
            .collect();
        assert_eq!(args.iter().filter(|&&arg| arg == "-i").count(), 1);
        assert!(args.windows(source.len()).any(|args| args == source));
        // Nothing but the source follows the shared options, so no capture size or format is forced.
        let (before, after) = args.split_at(5);
        assert_eq!(
            before,
            ["-nostdin", "-loglevel", "error", "-filter_threads", "1"]
        );
        assert_eq!(after[..source.len()], *source);
        assert_eq!(
            after[source.len()..],
            [
                "-an",
                "-sn",
                "-dn",
                "-vf",
                FILTER,
                "-c:v",
                "mjpeg",
                "-threads",
                "1",
                "-q:v",
                "5",
                "-f",
                "image2pipe",
                "pipe:1"
            ]
        );
    }
}

#[tokio::test(start_paused = true)]
async fn a_frame_split_across_a_check_cannot_represent_the_plate() {
    let (mut camera, output) = tokio::io::duplex(4096);
    let feed = Feed::new();
    let mut capture = Box::pin(frames(output, &feed, async { true }));
    let first = jpeg(20);
    camera.write_all(&first[..100]).await.unwrap();
    assert!(futures::poll!(&mut capture).is_pending());
    tokio::time::advance(std::time::Duration::from_millis(1)).await;
    let mut check = Box::pin(feed.picture_after(Instant::now()));
    tokio::time::advance(std::time::Duration::from_millis(1)).await;
    camera.write_all(&first[100..]).await.unwrap();
    assert!(futures::poll!(&mut capture).is_pending());
    assert!(futures::poll!(&mut check).is_pending());
    let next = jpeg(180);
    camera.write_all(&next).await.unwrap();
    assert!(futures::poll!(&mut capture).is_pending());
    assert_eq!(
        timeout(WAIT, check).await.unwrap().unwrap().jpeg().unwrap(),
        next
    );
}

#[tokio::test(start_paused = true)]
async fn split_markers_and_back_to_back_frames_reach_viewers_and_the_latest_still() {
    let first = jpeg(20);
    let second = jpeg(180);
    let end = first.len() - 1;
    let tail = [&first[end..], &second, &first[..5]].concat();
    let output = (&first[..1]).chain(&first[1..end]).chain(&tail[..]);
    let feed = Feed::new();
    let (_, mut viewer) = feed.subscribe();
    assert_eq!(
        frames(output, &feed, async { true }).await,
        Failure::Unreachable
    );
    for expected in [&first, &second] {
        let Read::Piece(Piece::Frame { bytes, key: true }) =
            timeout(WAIT, viewer.read()).await.unwrap()
        else {
            panic!("expected a JPEG key frame");
        };
        assert_eq!(bytes.as_ref(), expected.as_slice());
    }
    let (head, _) = feed.subscribe();
    assert!(matches!(head.as_slice(), [Piece::Frame { bytes, key: true }] if bytes == &second));
    assert_eq!(feed.still().unwrap().jpeg().unwrap(), second);
}

#[tokio::test]
async fn a_reassigned_device_never_releases_its_first_frame() {
    let feed = Feed::new();
    let picture = jpeg(33);
    let result = frames(picture.as_slice(), &feed, async { false }).await;
    assert_eq!(result, Failure::Unreachable);
    assert!(!feed.showing());
    assert!(feed.still().is_none());
}

#[tokio::test]
async fn an_oversized_frame_is_never_published_even_if_its_end_is_in_the_next_read() {
    let mut output = vec![0; MAX_FRAME];
    output[..2].copy_from_slice(&[0xff, 0xd8]);
    output.extend_from_slice(&[0xff, 0xd9]);
    let feed = Feed::new();
    assert_eq!(
        frames(&output[..], &feed, async { true }).await,
        Failure::Unsupported
    );
    assert!(!feed.showing());
    assert!(feed.still().is_none());
}

#[tokio::test(start_paused = true)]
async fn partial_bytes_do_not_extend_the_deadline() {
    let (mut writer, reader) = tokio::io::duplex(32);
    let feed = Feed::new();
    let start = Instant::now();
    let trickle = async {
        writer.write_all(&[0xff, 0xd8]).await.unwrap();
        tokio::time::sleep(WAIT / 2).await;
        writer.write_all(&[1]).await.unwrap();
    };
    let (failure, ()) = tokio::join!(frames(reader, &feed, async { true }), trickle);
    assert_eq!(failure, Failure::Unreachable);
    assert!((WAIT..WAIT + WAIT / 2).contains(&start.elapsed()));
    assert!(!feed.showing());
}

#[cfg(unix)]
#[tokio::test]
async fn a_child_that_exits_leaves_the_last_complete_frame() {
    let file = tempfile::NamedTempFile::new().unwrap();
    let picture = jpeg(90);
    std::fs::write(file.path(), &picture).unwrap();
    let mut command = Command::new("/bin/cat");
    command.arg(file.path());
    let feed = Feed::new();
    assert_eq!(
        run(command, &feed, async { true }).await,
        Failure::Unreachable
    );
    assert_eq!(feed.still().unwrap().jpeg().unwrap(), picture);
}

#[tokio::test]
async fn a_missing_executable_is_unreachable() {
    let dir = tempfile::tempdir().unwrap();
    let command = Command::new(dir.path().join("missing"));
    let feed = Feed::new();
    assert_eq!(
        run(command, &feed, async { true }).await,
        Failure::Unreachable
    );
    assert!(!feed.showing());
}
