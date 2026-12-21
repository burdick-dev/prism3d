//! A camera test opens one frame without applying the editor's draft.

use super::*;
use axum::{Router, routing::get};
use std::net::SocketAddr;

async fn probe(app: &App, request: Value, status: u16) -> reqwest::Response {
    let response = common::client()
        .post(format!("{}/api/printers/camera/test", app.url))
        .json(&request)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), status, "testing {}", request["source"]);
    response
}

// Check the whole response: no URL, credentials, printer serial or frame data.
async fn frame(app: &App, request: Value, kind: &str, size: (u32, u32), port: Option<u16>) -> u64 {
    let body: Value = probe(app, request, 200).await.json().await.unwrap();
    let bytes = body["bytes"].as_u64().unwrap();
    assert!(bytes > 0);
    let mut expected = json!({
        "kind":kind, "width":size.0, "height":size.1,
        "bytes":bytes, "elapsed_ms":body["elapsed_ms"].as_u64().unwrap()
    });
    if let Some(port) = port {
        expected["port"] = json!(port);
    }
    assert_eq!(body, expected);
    bytes
}

async fn failed(app: &App, request: Value, expected: Value) {
    let body: Value = probe(app, request, 502).await.json().await.unwrap();
    assert_eq!(body, expected);
}

#[tokio::test]
async fn rtsp_transport_warnings_never_log_a_draft_token() {
    let log = camera_log();
    let db = common::database().await;
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let (app, _) = workshop(&db, &format!("rtsp://{address}/saved")).await;
    let secret = Uuid::new_v4().to_string();
    let draft = format!("rtsp://camera.invalid:{}/live?key={secret}", address.port());
    let header = format!("Content-Base: {address}/live?key={secret}");
    let camera = tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        let (read, mut write) = stream.into_split();
        let (send, mut incoming) = mpsc::channel(1);
        tokio::spawn(requests(read, send));
        let describe = incoming.recv().await.unwrap();
        assert_eq!(describe.method, "DESCRIBE");
        // A missing scheme causes Retina to repair and warn with the full URL.
        let headers = ["Content-Type: application/sdp".into(), header];
        write
            .write_all(&reply(&describe.cseq, "200 OK", &headers, &sdp(&frames())))
            .await
            .unwrap();
        assert_eq!(incoming.recv().await.unwrap().method, "SETUP");
    });
    probe(&app, json!({"source":"url","camera":draft}), 502).await;
    camera.await.unwrap();
    assert!(!String::from_utf8_lossy(&log.0.lock().unwrap()).contains(&secret));
}

#[tokio::test]
async fn a_saved_rtsp_camera_decodes_a_key_frame_but_is_not_a_separate_still() {
    let db = common::database().await;
    let (address, camera) = rtsp_camera().await;
    let (app, id) = workshop(&db, &format!("rtsp://{SIGN_IN}@{address}/stream")).await;
    let saved = json!({"source":"saved","printer_id":id});
    frame(&app, saved, "rtsp", (64, 48), None).await;
    until(|| camera.open.load(Ordering::SeqCst) == 0).await;
    probe(&app, json!({"source":"snapshot","printer_id":id}), 404).await;
}

fn jpeg(width: u32) -> Vec<u8> {
    let mut bytes = Vec::new();
    image::codecs::jpeg::JpegEncoder::new(&mut bytes)
        .encode_image(&image::RgbImage::new(width, 16))
        .unwrap();
    bytes
}

#[tokio::test]
async fn testing_the_live_kind_separate_still_and_draft_url_never_changes_the_selection() {
    let db = common::database().await;
    let picture =
        |width| get(move || async move { ([("content-type", "image/jpeg")], jpeg(width)) });
    let stream = || async {
        let mut part = b"--cam\r\nContent-Type: image/jpeg\r\n\r\n".to_vec();
        part.extend(jpeg(32));
        part.extend_from_slice(b"\r\n--cam--\r\n");
        let headers = [("content-type", "multipart/x-mixed-replace; boundary=cam")];
        (headers, part)
    };
    let routes = Router::new()
        .route("/live", picture(24))
        .route("/still", picture(40))
        .route("/draft.jpg", get(stream));
    let camera: SocketAddr = common::serve_fake(routes).await.parse().unwrap();
    let (app, id) = workshop(&db, &format!("http://{SIGN_IN}@{camera}/live")).await;
    let origin = format!("http://{SIGN_IN}@camera.invalid:{}", camera.port());
    let still = json!({"snapshot_url":format!("{origin}/still?key=hidden")});
    assert_eq!(edit(&app, id, still).await.status(), 204);
    let before = listed(&app).await;

    // Auto expects MJPEG at /live. The working separate still must not mask that failure.
    let saved = json!({"source":"saved","printer_id":id});
    failed(&app, saved, json!({"error":"unsupported"})).await;
    let corrected = json!({"source":"saved","printer_id":id,"camera_kind":"snapshot"});
    frame(&app, corrected, "snapshot", (24, 16), None).await;
    let separate = json!({"source":"snapshot","printer_id":id});
    frame(&app, separate, "snapshot", (40, 16), None).await;
    let draft = json!({
        "source":"url","camera":format!("{origin}/draft.jpg?key=hidden"),"camera_kind":"mjpeg"
    });
    let bytes = frame(&app, draft, "mjpeg", (32, 16), None).await;
    assert_eq!(bytes, jpeg(32).len() as u64);

    let after = listed(&app).await;
    for field in ["camera", "camera_config", "camera_choices"] {
        assert_eq!(after[field], before[field], "{field}");
    }
}

#[tokio::test]
async fn an_admin_can_test_a_usb_device_before_adding_a_printer() {
    let db = common::database().await;
    let options = common::Options {
        cameras: prism3d::Cameras::new(Duration::ZERO).with_usb_test_pattern(),
        ..common::Options::default()
    };
    let app = common::serve_with(&db.pool, options).await;
    let catalog: Value = reqwest::get(format!("{}/api/printers/usb-cameras", app.url))
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let device = json!({"source":"usb","usb_id":catalog["devices"][0]["id"]});
    frame(&app, device, "usb", (32, 24), None).await;
    assert!(listed(&app).await.is_null());
}

#[tokio::test]
async fn testing_the_builtin_bambu_camera_bypasses_but_keeps_a_manual_override() {
    let db = common::database().await;
    let (address, _) = camera_over_tls().await;
    let port = address.parse::<SocketAddr>().unwrap().port();
    let (app, id) = bambu_printer(&db, "bambu-h3c", port).await;
    let change = json!({
        "name":"H3C","model":"bambu-h3c","address":"127.0.0.1:9",
        "camera":"http://camera.invalid/manual"
    });
    assert_eq!(edit(&app, id, change).await.status(), 204);
    let before = listed(&app).await;
    assert_eq!(before["camera"]["kind"], "mjpeg");
    let builtin = json!({"source":"builtin","printer_id":id});
    frame(&app, builtin, "rtsp", (64, 48), Some(port)).await;
    assert_eq!(listed(&app).await["camera"], before["camera"]);
}

#[tokio::test]
async fn bambu_failures_report_the_attempted_port_and_distinguish_liveview_from_bad_frames() {
    let db = common::database().await;
    // A bound but non-listening socket times out on macOS. Use a closed port.
    let refused = TcpListener::bind("127.0.0.1:0")
        .await
        .unwrap()
        .local_addr()
        .unwrap();
    let leaf = test_support::bambu_ca().issue("0938AC5B0600335");
    let (wrong, _) = camera_serving(Order::Shown, Some(tls_acceptor(leaf, &[]))).await;
    // The chamber fixture wraps text in JPEG markers, not decodable pixels.
    let malformed = chamber_camera(ACCESS_CODE).await;
    let rejected = chamber_camera("87654321").await;
    for (model, address, error) in [
        ("bambu-p1s", refused, "liveview"),
        ("bambu-h3c", wrong.parse().unwrap(), "certificate"),
        ("bambu-a1", malformed.parse().unwrap(), "no_frame"),
        ("bambu-a1", rejected.parse().unwrap(), "no_frame"),
    ] {
        let port = address.port();
        let (app, id) = bambu_printer(&db, model, port).await;
        let request = json!({"source":"saved","printer_id":id});
        failed(&app, request, json!({"error":error,"port":port})).await;
    }
}

#[tokio::test]
async fn bad_drafts_and_missing_selections_do_not_disclose_camera_details() {
    let db = common::database().await;
    let address: SocketAddr = camera_page(false).await.parse().unwrap();
    let (app, id) = workshop(&db, &format!("http://{address}/webcam/webrtc")).await;
    let origin = format!("http://{SIGN_IN}@camera.invalid:{}", address.port());
    for (path, error) in [("webcam/webrtc", "page"), ("missing", "unreachable")] {
        let draft = json!({"source":"url","camera":format!("{origin}/{path}?key=hidden")});
        failed(&app, draft, json!({"error":error})).await;
    }
    let loopback = format!("http://{SIGN_IN}@{address}/stream");
    for url in ["not a URL", &loopback] {
        let invalid = json!({"source":"url","camera":url});
        let body: Value = probe(&app, invalid, 422).await.json().await.unwrap();
        assert_eq!(body, json!({"error":"camera"}));
    }
    let clear = edit(&app, id, json!({"forget_camera":true})).await;
    assert_eq!(clear.status(), 204);
    for printer in [id, Uuid::new_v4()] {
        probe(&app, json!({"source":"saved","printer_id":printer}), 404).await;
    }
}

#[tokio::test]
async fn guests_and_members_cannot_start_a_camera_test() {
    let db = common::database().await;
    let (address, camera) = rtsp_camera().await;
    let peer: SocketAddr = address.parse().unwrap();
    let url = format!("rtsp://{SIGN_IN}@camera.invalid:{}/stream", peer.port());
    let provider = common::test_provider();
    let member = common::session_cookie(&db.pool, provider.id).await;
    for (cookie, status) in [(None, 401), (Some(member), 403)] {
        let options = common::Options {
            providers: vec![provider.clone()],
            cameras: prism3d::Cameras::with_fixture(Duration::ZERO, peer),
            ..common::Options::default()
        };
        let app = anonymous::serve_with_cookie(&db.pool, options, cookie).await;
        probe(&app, json!({"source":"url","camera":url}), status).await;
    }
    assert_eq!(camera.taken.load(Ordering::SeqCst), 0);
}
