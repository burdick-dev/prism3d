//! The frame rate belongs to a viewer, not to the shared camera reader.

use super::*;
use axum::{Router, routing::get};
use std::time::Instant;
use tokio_tungstenite::tungstenite::Error;

const WAIT: Duration = Duration::from_secs(10);

async fn mjpeg(app: &App, id: Uuid, query: &str) -> reqwest::Response {
    let url = format!("{}/api/printers/{id}/camera/mjpeg{query}", app.url);
    within(WAIT, reqwest::get(url)).await.unwrap()
}

async fn stream(app: &App, id: Uuid, fps: &str) -> Result<Socket, Error> {
    let url = format!(
        "{}/api/printers/{id}/camera/stream?fps={fps}",
        app.url.replace("http", "ws")
    );
    let (socket, _) = within(WAIT, tokio_tungstenite::connect_async(url)).await?;
    Ok(socket)
}

// Count whole fixture images, not HTTP chunks: a chunk may split or combine parts.
async fn mjpeg_frames(response: &mut reqwest::Response, count: usize) {
    assert_eq!(response.status(), 200);
    assert_eq!(
        response.headers()["content-type"],
        "multipart/x-mixed-replace; boundary=prism3d"
    );
    let mut pending = Vec::new();
    for _ in 0..count {
        let end = loop {
            if let Some(at) = pending.windows(2).position(|pair| pair == b"\xff\xd9") {
                break at + 2;
            }
            pending.extend_from_slice(&response.chunk().await.unwrap().expect("another part"));
        };
        let part = &pending[..end];
        assert!(part.trim_ascii_start().starts_with(b"--prism3d\r\n"));
        assert!(
            part.ends_with(b"\r\n\r\n\xff\xd8frame 0\xff\xd9")
                || part.ends_with(b"\r\n\r\n\xff\xd8frame 1\xff\xd9")
        );
        pending.drain(..end);
    }
}

pub(super) async fn socket_jpegs(socket: &mut Socket, count: usize, size: (u32, u32)) {
    for _ in 0..count {
        let Message::Binary(bytes) = next(socket).await else {
            panic!("expected a JPEG without a codec announcement");
        };
        assert!(bytes.starts_with(b"\xff\xd8") && bytes.ends_with(b"\xff\xd9"));
        assert!(!bytes[2..].windows(2).any(|pair| pair == b"\xff\xd8"));
        let frame = image::load_from_memory(&bytes).expect("a decodable JPEG");
        assert_eq!((frame.width(), frame.height()), size);
    }
}

// Start before the capped request so setup or buffering cannot shorten its two
// one-second intervals. The full viewer normally gets twelve frames in about
// a second; even five seconds would be too short if it inherited the cap.
async fn check_rates(
    started: Instant,
    three_capped: impl Future<Output = ()>,
    twelve_full: impl Future<Output = ()>,
) {
    tokio::join!(
        async {
            within(WAIT, three_capped).await;
            let elapsed = started.elapsed();
            assert!(
                elapsed >= Duration::from_millis(1700),
                "three frames at 1 fps arrived in {elapsed:?}"
            );
        },
        within(Duration::from_secs(5), twelve_full)
    );
}

#[tokio::test]
async fn a_capped_mjpeg_viewer_shares_one_reader_without_slowing_the_full_viewer() {
    let db = common::database().await;
    let requests = Arc::new(AtomicUsize::new(0));
    let counter = requests.clone();
    let route = get(move |headers| {
        counter.fetch_add(1, Ordering::SeqCst);
        mjpeg_stream(headers)
    });
    let address = common::serve_fake(Router::new().route("/stream", route)).await;
    let (app, id) = workshop(&db, &format!("http://{SIGN_IN}@{address}/stream")).await;

    let started = Instant::now();
    let mut capped = mjpeg(&app, id, "?fps=1").await;
    let mut full = mjpeg(&app, id, "").await;
    check_rates(
        started,
        mjpeg_frames(&mut capped, 3),
        mjpeg_frames(&mut full, 12),
    )
    .await;
    assert_eq!(requests.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn one_rtsp_connection_serves_capped_jpegs_and_full_rate_fmp4() {
    let db = common::database().await;
    let (address, camera) = rtsp_camera().await;
    let (app, id) = workshop(&db, &format!("rtsp://{SIGN_IN}@{address}/stream")).await;

    let started = Instant::now();
    let mut capped = stream(&app, id, "1").await.unwrap();
    let mut full = watch(&app, id).await;
    check_rates(started, socket_jpegs(&mut capped, 3, (64, 48)), async {
        let Message::Text(codec) = next(&mut full).await else {
            panic!("expected the H.264 codec first");
        };
        let codec: Value = serde_json::from_str(&codec).unwrap();
        assert!(codec["codec"].as_str().unwrap().starts_with("avc1.42"));
        assert_eq!(first_box(&next(&mut full).await), "ftyp");
        for _ in 0..12 {
            assert_eq!(first_box(&next(&mut full).await), "moof");
        }
    })
    .await;
    assert_eq!(camera.taken.load(Ordering::SeqCst), 1);
}

pub(super) async fn usb_workshop(db: &common::Database) -> (App, Uuid) {
    let (_, id) = workshop(db, "").await;
    let options = common::Options {
        cameras: prism3d::Cameras::new(WAIT).with_usb_test_pattern(),
        ..common::Options::default()
    };
    let app = common::serve_with(&db.pool, options).await;
    let catalog: Value = reqwest::get(format!("{}/api/printers/usb-cameras", app.url))
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let usb = catalog["devices"][0]["id"].as_str().unwrap();
    let selection = json!({"camera_source": format!("usb:{usb}")});
    assert_eq!(edit(&app, id, selection).await.status(), 204);
    (app, id)
}

#[tokio::test]
async fn removing_the_camera_closes_a_limited_socket_even_if_the_browser_stays_open() {
    let db = common::database().await;
    let (app, id) = usb_workshop(&db).await;
    let mut socket = stream(&app, id, "1").await.unwrap();
    socket_jpegs(&mut socket, 1, (32, 24)).await;
    assert_eq!(
        edit(&app, id, json!({"forget_camera":true})).await.status(),
        204
    );
    tokio::time::pause();
    tokio::time::advance(WAIT).await;
    tokio::time::resume();
    within(Duration::from_secs(3), async {
        while let Some(Ok(Message::Binary(_))) = socket.next().await {}
    })
    .await;
}

#[tokio::test]
async fn usb_websockets_keep_sending_individual_jpegs_at_each_viewers_rate() {
    let db = common::database().await;
    let (app, id) = usb_workshop(&db).await;
    let started = Instant::now();
    let mut capped = stream(&app, id, "1").await.unwrap();
    let mut full = watch(&app, id).await;
    check_rates(
        started,
        socket_jpegs(&mut capped, 3, (32, 24)),
        socket_jpegs(&mut full, 12, (32, 24)),
    )
    .await;
}

#[tokio::test]
async fn both_routes_accept_the_other_supported_frame_rates() {
    let db = common::database().await;
    let (app, id) = usb_workshop(&db).await;
    for fps in ["2", "5", "10", "15"] {
        let response = mjpeg(&app, id, &format!("?fps={fps}")).await;
        assert_eq!(response.status(), 200, "fps={fps}");
        let mut socket = stream(&app, id, fps).await.unwrap();
        socket_jpegs(&mut socket, 1, (32, 24)).await;
    }
}

#[tokio::test]
async fn invalid_frame_rates_fail_before_streaming_or_upgrading() {
    let db = common::database().await;
    let (app, id) = usb_workshop(&db).await;
    for fps in ["0", "3", "16", "-1", "1.5", "fast", ""] {
        let response = mjpeg(&app, id, &format!("?fps={fps}")).await;
        assert_eq!(response.status(), 400, "MJPEG fps={fps}");
        let Error::Http(refusal) = stream(&app, id, fps).await.unwrap_err() else {
            panic!("expected an HTTP refusal for WebSocket fps={fps}");
        };
        assert_eq!(refusal.status(), 400, "WebSocket fps={fps}");
    }
}

#[tokio::test]
async fn a_limit_does_not_enable_the_wrong_transport() {
    let db = common::database().await;
    let (app, id) = workshop(&db, "http://camera.invalid/feed").await;
    let mut socket = stream(&app, id, "2").await.unwrap();
    assert_eq!(first_error(&mut socket).await, r#"{"error":"unsupported"}"#);
    let change = json!({"camera":"rtsp://camera.invalid/live"});
    assert_eq!(edit(&app, id, change).await.status(), 204);
    assert_eq!(mjpeg(&app, id, "?fps=2").await.status(), 404);
}

#[tokio::test]
async fn a_capped_rtsp_viewer_still_receives_the_camera_error_as_json() {
    let db = common::database().await;
    let address = audio_camera().await;
    let (app, id) = workshop(&db, &format!("rtsp://{address}/stream")).await;
    let mut socket = stream(&app, id, "1").await.unwrap();
    assert_eq!(
        next(&mut socket).await,
        Message::Text(r#"{"error":"unsupported"}"#.into())
    );
}

#[tokio::test]
async fn a_failure_between_key_frames_is_not_dropped_by_the_cap() {
    let db = common::database().await;
    let (address, _) = camera_sending(Order::Reordered).await;
    let (app, id) = workshop(&db, &format!("rtsp://{SIGN_IN}@{address}/stream")).await;
    let mut socket = stream(&app, id, "1").await.unwrap();
    // The first key frame may already have arrived when the timestamps go backwards.
    let error = within(WAIT, first_error(&mut socket)).await;
    assert_eq!(error, r#"{"error":"unsupported"}"#);
}

#[tokio::test]
async fn a_capped_mjpeg_failure_keeps_its_status_and_reason() {
    let db = common::database().await;
    let address = camera_page(false).await;
    let (app, id) = workshop(&db, &format!("http://{address}/webcam/webrtc")).await;
    assert_eq!(mjpeg(&app, id, "?fps=1").await.status(), 502);
    assert_eq!(camera_failure(&app, id).await, json!({"error":"page"}));
}
