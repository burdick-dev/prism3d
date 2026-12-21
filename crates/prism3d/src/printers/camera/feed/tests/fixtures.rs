use super::*;

/// Cameras with one open `source` that reads nothing, so only viewers decide when it closes.
pub(super) fn open_camera(linger: Duration, source: &Source) -> (Cameras, Arc<Feed>) {
    let cameras = Cameras::new(linger);
    let feed = Arc::new(Feed::new());
    let task = tokio::spawn(std::future::pending::<()>()).abort_handle();
    let entry = Open {
        feed: feed.clone(),
        viewers: 0,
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
