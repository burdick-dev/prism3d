//! The real printer session, camera relay and printer API against one loopback printer.
use super::*;
use axum::{Json, http::StatusCode, response::Redirect};

fn front() -> Value {
    json!({"uid":"front", "name":"Chamber", "enabled":true, "service":"webrtc-camerastreamer",
        "stream_url":"/webcam/webrtc", "snapshot_url":"/private.jpg", "rotation":90,
        "flip_horizontal":true, "aspect_ratio":"4:3"})
}

fn top() -> Value {
    json!({"uid":"top", "name":"Overhead", "enabled":true, "service":"mjpegstreamer",
        "stream_url":"/redirect?token=private"})
}

async fn serve(report: Value, opens: Arc<AtomicUsize>) -> String {
    let router = moonraker_router(printer_fixture(true))
        .route(
            "/server/webcams/list",
            get(move |headers: HeaderMap| async move {
                assert_eq!(headers["x-api-key"], "printer-secret");
                Json(json!({"result":{"webcams":report}}))
            }),
        )
        .route(
            "/redirect",
            get(|| async { Redirect::temporary("/webcam/stream.mjpg") }),
        )
        .route(
            "/webcam/stream.mjpg",
            get(move |headers: HeaderMap| async move {
                assert!(!headers.contains_key("x-api-key"));
                assert!(!headers.contains_key("authorization"));
                opens.fetch_add(1, Ordering::Relaxed);
                (
                    [("content-type", "multipart/x-mixed-replace; boundary=x")],
                    b"\xff\xd8test\xff\xd9".as_slice(),
                )
            }),
        );
    common::serve_fake(router).await
}

async fn printer(app: &App) -> Value {
    let data = list_printers(app, "").await;
    serde_json::from_str::<Value>(&data).unwrap()[0].take()
}

/// The printer list must hold no webcam address, no printer key and no camera secret.
async fn listed_without_secrets(app: &App) {
    let response = common::client()
        .get(format!("{}/api/printers", app.url))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 200);
    let data = response.text().await.unwrap();
    let listed: Vec<Value> = serde_json::from_str(&data).unwrap();
    assert_eq!(listed.len(), 1);
    for (what, text) in [
        ("a camera secret", "private"),
        ("the printer key", "printer-secret"),
        ("a webcam address", "stream_url"),
    ] {
        assert!(!data.contains(text), "the listing holds {what}"); // allow-text-assert: proves the secret is absent from the listing
    }
}

#[tokio::test]
async fn the_printer_list_never_shows_a_webcams_address_the_printers_key_or_a_cameras_secrets() {
    let (db, app) = common::serve_with_database().await;
    let guest = anonymous::serve(&db).await;
    let address = serve(json!([front(), top()]), Arc::default()).await;
    let mut body = snapmaker(&address);
    body["camera_source"] = json!("custom");
    body["camera"] = json!("rtsp://example:private@camera.local/live?key=private");
    assert_eq!(add_printer(&app, "", &body).await.status(), 201);
    wait_for_job(&app, "").await;
    let saved = printer(&app).await;
    assert_eq!(saved["camera"]["shown"], "rtsp://camera.local/live");
    let id = saved["id"].as_str().unwrap().parse().unwrap();
    for (source, shown) in [
        ("custom", json!("rtsp://camera.local/live")),
        ("uid:top", json!("Overhead")),
        ("automatic", json!("Chamber")),
        ("disabled", Value::Null),
    ] {
        assert_eq!(choose(&app, id, &address, source).await, 204, "{source}");
        assert_eq!(printer(&app).await["camera"]["shown"], shown, "{source}");
        listed_without_secrets(&app).await;
        listed_without_secrets(&guest).await;
    }
}

async fn snapshot(app: &App, id: Uuid) -> reqwest::Response {
    common::client()
        .get(format!("{}/api/printers/{id}/camera/snapshot", app.url))
        .send()
        .await
        .unwrap()
}

async fn choose(app: &App, id: Uuid, address: &str, source: &str) -> StatusCode {
    let mut body = edit_body("Snapmaker", address);
    body["camera_source"] = json!(source);
    edit(app, id, &body).await.status()
}

#[tokio::test]
async fn automatic_is_lazy_and_relay_never_forwards_the_key_or_follows_redirects() {
    let (db, app) = common::serve_with_database().await;
    let opens = Arc::new(AtomicUsize::new(0));
    let mut off = top();
    off["uid"] = json!("off");
    off["enabled"] = json!(false);
    let address = serve(json!([off, front(), top()]), opens.clone()).await;
    let added = add_printer(&app, "", &snapmaker(&address)).await;
    assert_eq!(added.status(), 201);
    wait_for_job(&app, "").await;
    let p = printer(&app).await;
    let id = p["id"].as_str().unwrap().parse().unwrap();
    assert_eq!(opens.load(Ordering::Relaxed), 0);
    assert_eq!(p["camera_choices"]["source"], "automatic");
    assert_eq!(p["camera_choices"]["automatic"], "front");
    assert_eq!(p["camera"]["shown"], "Chamber");
    assert_eq!(p["camera"]["kind"], "webrtc");
    assert_eq!(p["camera"]["mjpeg_fallback"], true);
    let orientation = &p["camera"]["orientation"];
    assert_eq!(orientation["rotation"], 90);
    assert_eq!(orientation["aspect_ratio"], "4:3");
    assert_eq!(orientation["flip_horizontal"], true);
    let guest = anonymous::serve(&db).await;
    let guest_view = printer(&guest).await;
    assert!(guest_view.get("camera_choices").is_none());
    assert_eq!(guest_view["camera"]["shown"], "");
    assert_eq!(guest_view["camera"]["orientation"], *orientation);
    let photo = snapshot(&app, id).await;
    assert_eq!(photo.status(), 200);
    assert_eq!(&photo.bytes().await.unwrap()[..], b"\xff\xd8test\xff\xd9");
    for refused in ["uid:off", "uid:unknown", "uid:../unsafe", "custom"] {
        assert_eq!(choose(&app, id, &address, refused).await, 422);
    }
    assert_eq!(choose(&app, id, &address, "uid:top").await, 204);
    assert_eq!(printer(&app).await["camera"]["shown"], "Overhead");
    assert_eq!(snapshot(&app, id).await.status(), 502);
    assert_eq!(opens.load(Ordering::Relaxed), 1);
    assert_eq!(choose(&app, id, &address, "disabled").await, 204);
    assert!(printer(&app).await["camera"].is_null());
    assert_eq!(snapshot(&app, id).await.status(), 404);
}

#[tokio::test]
async fn a_webcam_mounted_upside_down_is_shown_turned_half_way_round() {
    let (_db, app) = common::serve_with_database().await;
    let mut upside_down = front();
    upside_down["rotation"] = json!(180);
    let address = serve(json!([upside_down]), Arc::default()).await;
    assert_eq!(
        add_printer(&app, "", &snapmaker(&address)).await.status(),
        201
    );
    wait_for_job(&app, "").await;
    assert_eq!(
        printer(&app).await["camera"]["orientation"]["rotation"],
        180
    );
}

#[tokio::test]
async fn a_zero_override_is_distinct_from_the_discovered_rotation_and_can_be_reset() {
    let (_db, app) = common::serve_with_database().await;
    let address = serve(json!([front()]), Arc::default()).await;
    let mut body = snapmaker(&address);
    body["camera_rotation"] = json!(45);
    let refused = add_printer(&app, "", &body).await;
    assert_eq!(refused.status(), 422);
    assert_eq!(
        refused.json::<Value>().await.unwrap()["error"],
        "camera_rotation"
    );

    body["camera_rotation"] = json!(0);
    assert_eq!(add_printer(&app, "", &body).await.status(), 201);
    wait_for_job(&app, "").await;
    let saved = printer(&app).await;
    let id = saved["id"].as_str().unwrap().parse().unwrap();
    assert_eq!(saved["camera_rotation"], 0);
    assert_eq!(saved["camera"]["orientation"]["rotation"], 90);
    assert_eq!(saved["camera"]["orientation"]["flip_horizontal"], true);

    let mut change = edit_body("Renamed", &address);
    assert_eq!(edit(&app, id, &change).await.status(), 204);
    assert_eq!(printer(&app).await["camera_rotation"], 0);
    change["camera_rotation"] = Value::Null;
    assert_eq!(edit(&app, id, &change).await.status(), 204);
    let restored = printer(&app).await;
    assert!(restored.get("camera_rotation").is_none());
    assert_eq!(restored["camera"], saved["camera"]);
    assert_eq!(restored["camera_choices"], saved["camera_choices"]);
}

#[tokio::test]
async fn resuming_keeps_automatic_stable_and_removing_a_pinned_camera_never_switches() {
    let (db, app) = common::serve_with_database().await;
    let address = serve(json!([front(), top()]), Arc::default()).await;
    let saved = add_printer(&app, "", &snapmaker(&address)).await;
    assert_eq!(saved.status(), 201);
    wait_for_job(&app, "").await;
    let id = printer(&app).await["id"].as_str().unwrap().parse().unwrap();
    app.state.printer.sessions().stop(id);
    // Reorder the stored prior selection to simulate a changed Moonraker order on resume.
    crate::machines_sql!(
        &db.pool,
        sqlx::query("update printers set automatic_camera = 'top'"),
        execute
    )
    .unwrap();
    app.state.printer.resume().await.unwrap();
    tokio::time::timeout(Duration::from_secs(3), async {
        while printer(&app).await["camera"].is_null() {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert_eq!(printer(&app).await["camera"]["shown"], "Overhead");
    assert_eq!(choose(&app, id, &address, "uid:top").await, 204);
    let replacement = serve(json!([front()]), Arc::default()).await;
    assert_eq!(
        edit(&app, id, &edit_body("Snapmaker", &replacement))
            .await
            .status(),
        204
    );
    tokio::time::timeout(Duration::from_secs(3), async {
        while printer(&app).await["camera_choices"]["automatic"] != "front" {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    let unavailable = printer(&app).await;
    assert!(unavailable["camera"].is_null());
    assert_eq!(unavailable["camera_choices"]["source"], "uid:top");
    assert_eq!(choose(&app, id, &replacement, "uid:top").await, 204);
    assert_eq!(snapshot(&app, id).await.status(), 404);
    assert_eq!(choose(&app, id, &replacement, "automatic").await, 204);
    assert_eq!(printer(&app).await["camera"]["shown"], "Chamber");
}

#[tokio::test]
async fn manual_urls_survive_discovery_and_blank_edits_and_forgetting_opts_out() {
    let (_db, app) = common::serve_with_database().await;
    let address = serve(json!([front()]), Arc::default()).await;
    let mut body = snapmaker(&address);
    body["camera_source"] = json!("custom");
    assert_eq!(add_printer(&app, "", &body).await.status(), 422);
    body["camera"] = json!("rtsp://example:private@camera.local/live?key=private");
    assert_eq!(add_printer(&app, "", &body).await.status(), 201);
    wait_for_job(&app, "").await;
    let id = printer(&app).await["id"].as_str().unwrap().parse().unwrap();
    assert_eq!(choose(&app, id, &address, "custom").await, 204);
    let saved = printer(&app).await;
    assert_eq!(saved["camera"]["shown"], "rtsp://camera.local/live");
    assert_eq!(saved["camera_choices"]["source"], "custom");
    assert!(saved["camera_choices"]["revision"].is_string());
    assert_eq!(saved["camera_choices"]["automatic"], "front");
    let mut forget = edit_body("Snapmaker", &address);
    forget["forget_camera"] = json!(true);
    assert_eq!(edit(&app, id, &forget).await.status(), 204);
    assert_eq!(printer(&app).await["camera_choices"]["source"], "disabled");
    assert!(printer(&app).await["camera"].is_null());
}

#[tokio::test]
async fn an_image_failure_reports_the_mjpeg_error_not_the_webrtc_error() {
    use futures::StreamExt;
    let (_db, app) = common::serve_with_database().await;
    let router = moonraker_router(printer_fixture(true))
        .route(
            "/server/webcams/list",
            get(|| async { Json(json!({"result":{"webcams":[front()]}})) }),
        )
        .route(
            "/webcam/webrtc",
            axum::routing::post(|| async { Json(json!({"error":"no compatible codec"})) }),
        )
        .route(
            "/webcam/stream.mjpg",
            get(|| async { StatusCode::SERVICE_UNAVAILABLE }),
        );
    let address = common::serve_fake(router).await;
    assert_eq!(
        add_printer(&app, "", &snapmaker(&address)).await.status(),
        201
    );
    wait_for_job(&app, "").await;
    let id = printer(&app).await["id"].as_str().unwrap().to_owned();
    let base = format!("{}/api/printers/{id}/camera", app.url);
    let url = format!("{}/stream", base.replacen("http", "ws", 1));
    let (mut socket, _) = tokio_tungstenite::connect_async(url).await.unwrap();
    let reply = socket.next().await.unwrap().unwrap().into_text().unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&reply).unwrap()["error"],
        "unsupported"
    );
    assert_eq!(
        reqwest::get(format!("{base}/mjpeg"))
            .await
            .unwrap()
            .status(),
        502
    );
    let result: Value = reqwest::get(format!("{base}/failure"))
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(result["error"], "unreachable");
}

#[tokio::test]
async fn a_pending_first_frame_cannot_outlive_a_selection_change() {
    let (_db, app) = common::serve_with_database().await;
    let waiting = Arc::new(tokio::sync::Notify::new());
    let release = Arc::new(tokio::sync::Notify::new());
    let (ready, resume) = (waiting.clone(), release.clone());
    let router = moonraker_router(printer_fixture(true))
        .route(
            "/server/webcams/list",
            get(|| async { Json(json!({"result":{"webcams":[front(),top()]}})) }),
        )
        .route(
            "/webcam/stream.mjpg",
            get(move || async move {
                ready.notify_one();
                resume.notified().await;
                (
                    [("content-type", "multipart/x-mixed-replace; boundary=x")],
                    b"\xff\xd8late\xff\xd9".as_slice(),
                )
            }),
        );
    let address = common::serve_fake(router).await;
    assert_eq!(
        add_printer(&app, "", &snapmaker(&address)).await.status(),
        201
    );
    wait_for_job(&app, "").await;
    let id = printer(&app).await["id"].as_str().unwrap().parse().unwrap();
    let url = format!("{}/api/printers/{id}/camera/mjpeg", app.url);
    let pending = tokio::spawn(common::client().get(url).send());
    tokio::time::timeout(Duration::from_secs(3), waiting.notified())
        .await
        .unwrap();
    assert_eq!(choose(&app, id, &address, "uid:top").await, 204);
    release.notify_one();
    assert_eq!(pending.await.unwrap().unwrap().status(), 404);
}
