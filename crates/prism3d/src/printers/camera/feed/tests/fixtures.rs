use super::*;

/// Cameras with one open `source` that reads nothing, so only viewers decide when it closes.
pub(super) fn open_camera(linger: Duration, source: &Source) -> (Cameras, Arc<Feed>) {
    let cameras = Cameras::new(linger);
    let feed = Arc::new(Feed::new());
    let task = tokio::spawn(std::future::pending::<()>()).abort_handle();
    let entry = Open {
        feed: feed.clone(),
        viewers: 0,
        test_only: false,
        no_linger: false,
        lingers: 0,
        task,
    };
    cameras
        .0
        .open
        .lock()
        .unwrap()
        .insert(source.key(cameras.0.salt), entry);
    (cameras, feed)
}

pub(super) fn is_open(cameras: &Cameras, source: &Source) -> bool {
    cameras
        .0
        .open
        .lock()
        .unwrap()
        .contains_key(&source.key(cameras.0.salt))
}

pub(super) fn failed(cameras: &Cameras, source: &Source, failure: Failure) {
    let mut failures = cameras.0.failures.lock().unwrap();
    failures.insert(source.key(cameras.0.salt), failure);
}

#[tokio::test]
async fn usb_shares_capture_until_the_last_viewer_leaves_then_stops_immediately() {
    let cameras = Cameras::new(Duration::from_secs(60)).with_usb_test_pattern();
    let source = Source::Usb(usb_pattern_id(&cameras).await);
    let mut first = cameras.watch(&source);
    let second = cameras.watch(&source);
    assert!(Arc::ptr_eq(&first.watch.feed, &second.watch.feed));
    let Some(Piece::Frame { bytes, .. }) = first.next().await else {
        panic!("no test frame");
    };
    assert_eq!(cameras.snapshot(&source).await.unwrap(), bytes);
    drop(first);
    assert!(is_open(&cameras, &source));
    drop(second);
    assert!(!is_open(&cameras, &source));
}

async fn usb_pattern_id(cameras: &Cameras) -> Uuid {
    let id = Uuid::new_v5(&Uuid::NAMESPACE_URL, b"prism3d:usb:test-pattern");
    cameras.usb_selection(&id.to_string()).await.unwrap();
    id
}

#[tokio::test]
async fn a_pattern_probe_requires_capture_and_releases_the_reader_even_when_ffmpeg_is_missing() {
    let cameras = Cameras::new(Duration::from_secs(60))
        .with_usb_mode("test-pattern")
        .unwrap();
    let source = Source::Usb(usb_pattern_id(&cameras).await);
    let result = cameras.probe(&source).await;
    // The optional USB image installs FFmpeg. A normal server must not
    // silently substitute the in-process fixture when capture can't start.
    if std::path::Path::new("/usr/bin/ffmpeg").is_file() {
        let bytes = result.unwrap().jpeg().unwrap();
        let frame = crate::jpeg::decode(&bytes).unwrap();
        assert_eq!((frame.width(), frame.height()), (640, 360));
    } else {
        assert_eq!(result.unwrap_err(), "unreachable");
    }
    assert!(!is_open(&cameras, &source));
    assert_eq!(cameras.failure(&source), None);
}

#[tokio::test(start_paused = true)]
async fn testing_a_stalled_feed_cannot_succeed_from_its_held_frame() {
    let source = entered("http://camera/video");
    let (cameras, feed) = open_camera(Duration::ZERO, &source);
    let bytes = Bytes::from_static(b"last picture");
    feed.keep_still(Still::Jpeg(bytes.clone()));
    feed.send(Piece::Frame { bytes, key: true }, Keep::After(0));
    let _viewer = cameras.watch(&source);
    assert_eq!(cameras.probe(&source).await.unwrap_err(), "unreachable");
    assert!(is_open(&cameras, &source));
}

#[tokio::test]
async fn a_viewer_that_joins_a_test_receives_the_current_failure_reason() {
    let source = entered("http://127.0.0.1/blocked");
    let cameras = Cameras::new(Duration::ZERO);
    failed(&cameras, &source, Failure::Page);
    assert_eq!(cameras.probe(&source).await.unwrap_err(), "unsupported");
    assert_eq!(cameras.failure(&source), Some(Failure::Page));

    // On the single-thread runtime neither reader runs until we await below.
    let check = cameras.join(&source, true);
    let mut viewer = cameras.watch(&source);
    assert!(Arc::ptr_eq(&check.watch.feed, &viewer.watch.feed));
    drop(check);
    assert!(matches!(
        viewer.next().await,
        Some(Piece::Failed(Failure::Unsupported))
    ));
    assert_eq!(cameras.failure(&source), Some(Failure::Unsupported));
}
