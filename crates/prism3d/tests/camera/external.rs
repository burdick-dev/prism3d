//! Manual camera settings and the effective camera on the card. Only
//! explicitly opened, local fixtures may serve camera data.

use super::{App, Uuid, Value, anonymous, common, edit, json, listed, workshop};
use crate::machines_sql;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

const STILL: &str =
    "https://hidden-user:hidden-password@still.test:8443/hidden-path?key=hidden-key";
const ORIGIN: &str = "https://still.test:8443";

fn picture() -> Vec<u8> {
    let mut data = Vec::new();
    jpeg_encoder::Encoder::new(&mut data, 90)
        .encode(&[96; 24 * 16 * 3], 24, 16, jpeg_encoder::ColorType::Rgb)
        .unwrap();
    data
}

#[tokio::test]
async fn jpeg_viewers_and_stills_share_one_poll_and_stop_without_a_linger() {
    let db = common::database().await;
    let calls = Arc::new(AtomicUsize::new(0));
    let counter = calls.clone();
    let router = axum::Router::new().route(
        "/frame.jpg",
        axum::routing::get(move || async move {
            counter.fetch_add(1, Ordering::SeqCst);
            ([("content-type", "image/jpeg")], picture())
        }),
    );
    let camera = common::serve_fake(router).await;
    let (app, id) = workshop(&db, &format!("http://{camera}/frame.jpg")).await;
    let url = format!("{}/api/printers/{id}/camera/mjpeg", app.url);
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    let (a, b) = tokio::join!(reqwest::get(&url), reqwest::get(&url));
    let (a, b) = (a.unwrap(), b.unwrap());
    assert_eq!(a.status(), 200);
    assert_eq!(b.status(), 200);
    let still = super::snapshot(&app, id).await;
    assert_eq!(still.headers()["content-type"], "image/jpeg");
    assert_eq!(still.headers()["cache-control"], "no-store");
    let frame = image::load_from_memory(&still.bytes().await.unwrap()).unwrap();
    assert_eq!((frame.width(), frame.height()), (24, 16));
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    drop((a, b));
    tokio::time::sleep(std::time::Duration::from_millis(1150)).await;
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn a_secondary_still_owns_snapshots_without_replacing_the_live_stream() {
    let db = common::database().await;
    let routes = axum::Router::new()
        .route("/stream", axum::routing::get(super::mjpeg_stream))
        .route(
            "/still",
            axum::routing::get(|| async { ([("content-type", "image/jpeg")], picture()) }),
        );
    let camera = common::serve_fake(routes).await;
    let (app, id) = workshop(&db, &format!("http://{}@{camera}/stream", super::SIGN_IN)).await;
    let origin = format!(
        "http://camera.invalid:{}",
        camera.split_once(':').unwrap().1
    );
    saved(&app, id, json!({"snapshot_url":format!("{origin}/still")})).await;
    let live = reqwest::get(format!("{}/api/printers/{id}/camera/mjpeg", app.url))
        .await
        .unwrap();
    assert_eq!(live.status(), 200);
    let jpeg = super::snapshot(&app, id).await.bytes().await.unwrap();
    assert_eq!(image::load_from_memory(&jpeg).unwrap().width(), 24);
    saved(
        &app,
        id,
        json!({"snapshot_url":format!("{origin}/missing")}),
    )
    .await;
    assert_eq!(super::snapshot(&app, id).await.status(), 502);
    saved(&app, id, json!({"forget_snapshot_url":true})).await;
    assert!(
        super::snapshot(&app, id)
            .await
            .bytes()
            .await
            .unwrap()
            .starts_with(b"\xff\xd8frame")
    );
}

async fn saved(app: &App, id: Uuid, change: Value) -> Value {
    assert_eq!(edit(app, id, change).await.status(), 204);
    listed(app).await
}

async fn refused(app: &App, id: Uuid, mut change: Value) {
    let before = listed(app).await;
    change["name"] = json!("Must not be saved");
    let response = edit(app, id, change.clone()).await;
    assert_eq!(response.status(), 422, "{change}");
    let body: Value = response.json().await.unwrap();
    assert_eq!(body, json!({"error": "camera"}));
    let after = listed(app).await;
    for field in ["name", "camera", "camera_config", "camera_choices"] {
        assert_eq!(after[field], before[field], "{field} after {change}");
    }
}

#[tokio::test]
async fn a_recognized_still_address_shows_its_origin_without_its_secrets_and_keeps_auto_detection()
{
    let db = common::database().await;
    let (app, id) = workshop(&db, "").await;
    let guest = anonymous::serve(&db).await;
    let mut last = None;
    for endpoint in [
        "hidden-frame.jpg?key=hidden-key",
        "hidden-frame.jpeg",
        "hidden-path/snapshot",
        "hidden-path/?action=snapshot&key=hidden-key",
    ] {
        let url = format!("http://hidden-user:hidden-password@camera.test:8080/{endpoint}");
        let printer = saved(&app, id, json!({"camera": url})).await;
        let revision = printer["camera"]["revision"]
            .as_str()
            .unwrap()
            .parse::<Uuid>()
            .unwrap();
        assert_ne!(last.replace(revision), Some(revision));
        let shared = listed(&guest).await;
        assert_eq!(
            shared["camera"],
            json!({"kind":"snapshot","shown":"","revision":revision})
        );
        assert_eq!(
            printer["camera"],
            json!({"kind":"snapshot","shown":"http://camera.test:8080","revision":revision})
        );
        assert_eq!(
            printer["camera_config"],
            json!({"custom":true,"kind":"auto"})
        );
        assert!(!printer.to_string().contains("hidden-")); // allow-text-assert: proves the camera's secrets are absent from the listing
    }
}

#[tokio::test]
async fn an_http_camera_can_change_kind_without_reentering_its_address_or_showing_its_secrets() {
    let db = common::database().await;
    let (app, id) = workshop(&db, "https://camera.test/feed.jpg").await;
    let stream = saved(
        &app,
        id,
        json!({"camera_source":"custom","camera":"","camera_kind":"mjpeg"}),
    )
    .await;
    assert_eq!(stream["camera"]["kind"], "mjpeg");
    assert_eq!(stream["camera_config"]["kind"], "mjpeg");
    assert_eq!(stream["camera_config"]["auto_snapshot"], true);
    saved(&app, id, json!({"snapshot_url":STILL})).await;
    let auto = saved(&app, id, json!({"camera_kind":"auto"})).await;
    assert_eq!(auto["camera"]["kind"], "snapshot");
    assert_eq!(auto["camera_config"]["kind"], "auto");
    assert!(auto["camera_config"].get("snapshot").is_none());

    let still = saved(&app, id, json!({"camera":STILL,"camera_kind":"snapshot"})).await;
    assert_eq!(still["camera"]["kind"], "snapshot");
    assert_eq!(still["camera"]["shown"], ORIGIN);
    assert_eq!(
        still["camera_config"],
        json!({"custom":true,"kind":"snapshot"})
    );
    assert!(!still.to_string().contains("hidden-")); // allow-text-assert: proves the camera's secrets are absent from the listing
    let kept = saved(&app, id, json!({"camera":""})).await;
    assert_eq!(kept["camera"], still["camera"]);
    assert_eq!(kept["camera_config"], still["camera_config"]);
}

#[tokio::test]
async fn a_separate_still_can_be_kept_replaced_and_removed_without_changing_the_stream_or_showing_its_secrets()
 {
    let db = common::database().await;
    let (app, id) = workshop(
        &db,
        "rtsp://hidden-user:hidden-pass@live.test/feed?key=hidden-key",
    )
    .await;
    let original = listed(&app).await;
    let printer = saved(&app, id, json!({"snapshot_url":STILL})).await;
    let revision = &original["camera"]["revision"];
    let still = &printer["camera"]["still_revision"];
    assert!(still.as_str().unwrap().parse::<Uuid>().is_ok());
    assert_eq!(
        printer["camera"],
        json!({"kind":"rtsp","shown":"rtsp://live.test/feed","revision":revision,"still_revision":still})
    );
    assert_eq!(
        printer["camera_config"],
        json!({"custom":true,"kind":"auto","snapshot":ORIGIN})
    );
    assert!(!printer.to_string().contains("hidden-")); // allow-text-assert: proves the camera's secrets are absent from the listing
    let guest = listed(&anonymous::serve(&db).await).await;
    assert!(guest.get("camera_config").is_none());
    assert_eq!(guest["camera"]["kind"], "rtsp");
    assert_eq!(guest["camera"]["shown"], "");
    assert!(!guest.to_string().contains("still.test")); // allow-text-assert: proves the still's address is absent from a guest's listing

    let kept = saved(&app, id, json!({"camera":"","snapshot_url":"  "})).await;
    assert_eq!(kept["camera_config"], printer["camera_config"]);
    let replaced = saved(&app, id, json!({"snapshot_url":"http://other.test/photo"})).await;
    assert_eq!(replaced["camera_config"]["snapshot"], "http://other.test");
    assert_eq!(replaced["camera"]["revision"], *revision);
    assert_ne!(replaced["camera"]["still_revision"], *still);
    let removed = saved(&app, id, json!({"forget_snapshot_url":true})).await;
    assert_eq!(
        removed["camera_config"],
        json!({"custom":true,"kind":"auto"})
    );
    assert_eq!(removed["camera"], original["camera"]);
}

#[tokio::test]
async fn changing_the_live_source_drops_the_old_still_unless_a_replacement_is_supplied_and_never_shows_its_secrets()
 {
    let db = common::database().await;
    let (app, id) = workshop(&db, "http://first.test/stream").await;
    let first = saved(
        &app,
        id,
        json!({"snapshot_url":STILL,"camera_kind":"mjpeg"}),
    )
    .await;
    assert_eq!(first["camera_config"]["snapshot"], ORIGIN);
    let next = saved(
        &app,
        id,
        json!({"camera":"http://next.test/live","snapshot_url":""}),
    )
    .await;
    assert_eq!(next["camera_config"], json!({"custom":true,"kind":"auto"}));
    assert_eq!(next["camera"]["shown"], "http://next.test/live");

    let pair = saved(
        &app,
        id,
        json!({"camera":"rtsp://new.test/live","snapshot_url":STILL}),
    )
    .await;
    assert_eq!(pair["camera"]["kind"], "rtsp");
    assert_eq!(pair["camera_config"]["snapshot"], ORIGIN);
    let automatic = saved(&app, id, json!({"camera_source":"automatic"})).await;
    assert_eq!(automatic["camera_choices"]["source"], "automatic");
    assert!(automatic.get("camera_config").is_none());
    assert!(automatic["camera"].is_null());
    let still = saved(&app, id, json!({"snapshot_url":STILL})).await;
    assert_eq!(still["camera_choices"]["source"], "automatic");
    assert_still_only_without_secrets(&still);

    let replacement = saved(
        &app,
        id,
        json!({"camera":"http://next.test/live","snapshot_url":"http://next.test/still"}),
    )
    .await;
    assert_eq!(replacement["camera"]["kind"], "mjpeg");
    assert_eq!(replacement["camera_config"]["snapshot"], "http://next.test");
}

fn assert_still_only_without_secrets(printer: &Value) {
    let camera = &printer["camera"];
    assert_eq!(camera["kind"], "snapshot");
    assert_eq!(camera["shown"], ORIGIN);
    assert!(camera["revision"].is_string());
    assert_eq!(camera["revision"], camera["still_revision"]);
    assert_eq!(
        printer["camera_config"],
        json!({"custom":false,"kind":"auto","snapshot":ORIGIN})
    );
    assert!(!printer.to_string().contains("hidden-")); // allow-text-assert: proves the camera's secrets are absent from the listing
}

#[tokio::test]
async fn a_prusalink_printer_can_have_just_a_still_that_hides_its_secrets() {
    let (db, app) = common::serve_with_database().await;
    let id = Uuid::new_v4();
    machines_sql!(
        &db.pool,
        sqlx::query(
            "insert into printers (id, name, protocol, address, status, model, access_token)
             values ($1, 'Core', 'prusalink', 'http://127.0.0.1:9', 'connected', 'prusa-core-one', 'fixture-key')",
        )
        .bind(id),
        execute
    )
    .unwrap();
    let still = saved(
        &app,
        id,
        json!({"name":"Core","model":"prusa-core-one","snapshot_url":STILL}),
    )
    .await;
    assert_still_only_without_secrets(&still);
    let removed = saved(
        &app,
        id,
        json!({"name":"Core","model":"prusa-core-one","forget_snapshot_url":true}),
    )
    .await;
    assert!(removed.get("camera_config").is_none());
    assert!(removed["camera"].is_null());
}

#[tokio::test]
async fn disabling_or_forgetting_a_camera_removes_both_addresses() {
    let db = common::database().await;
    let (app, id) = workshop(&db, "").await;
    for clear in [
        json!({"camera_source":"disabled"}),
        json!({"forget_camera":true}),
    ] {
        let pair = saved(
            &app,
            id,
            json!({"camera":"http://live.test/feed","snapshot_url":STILL}),
        )
        .await;
        assert_eq!(pair["camera"]["kind"], "mjpeg");
        assert_eq!(pair["camera_config"]["snapshot"], ORIGIN);
        let off = saved(&app, id, clear).await;
        assert_eq!(off["camera_choices"]["source"], "disabled");
        assert!(off.get("camera_config").is_none());
        assert!(off["camera"].is_null());
    }
    refused(&app, id, json!({"snapshot_url":STILL})).await;
}

#[tokio::test]
async fn a_separate_still_is_refused_with_a_disabled_or_snapshot_camera() {
    let db = common::database().await;
    let (app, id) = workshop(&db, "https://camera.test/frame.jpg").await;
    for conflict in [
        json!({"snapshot_url":STILL}),
        json!({"camera":"https://other.test/snapshot","snapshot_url":STILL}),
        json!({"camera":"https://other.test/feed","camera_kind":"snapshot","snapshot_url":STILL}),
        json!({"camera_source":"disabled","snapshot_url":STILL}),
    ] {
        refused(&app, id, conflict).await;
    }
}

#[tokio::test]
async fn unsafe_still_addresses_are_refused_without_saving_any_part_of_the_edit() {
    let db = common::database().await;
    let (app, id) = workshop(&db, "http://live.test/stream").await;
    let original = saved(&app, id, json!({"snapshot_url":STILL})).await;
    assert_eq!(original["camera_config"]["snapshot"], ORIGIN);
    for url in [
        "not an address",
        "ftp://camera.test/frame.jpg",
        "rtsp://127.1/live",
        "rtsp://[fe80::1]/live",
        "http://169.254.169.254/stream",
        "http://localhost:8090/stream",
        "http://localhost/snapshot",
        "https://127.0.0.1/hidden-frame.jpg",
        "http://[::1]/frame.jpeg",
        "http://169.254.1.1/snapshot",
        "http://[fe80::1]/snapshot",
        "http://169.254.169.254/?action=snapshot",
        "http://[fd00:ec2::254]/snapshot",
    ] {
        refused(&app, id, json!({"camera":url})).await;
        refused(&app, id, json!({"snapshot_url":url})).await;
    }
    refused(
        &app,
        id,
        json!({"camera":"http://127.0.0.1/feed","camera_kind":"snapshot"}),
    )
    .await;
    for kind in ["snapshot", "mjpeg", "invalid"] {
        refused(
            &app,
            id,
            json!({"camera":"rtsp://cam.test/live","camera_kind":kind}),
        )
        .await;
    }
    refused(
        &app,
        id,
        json!({"camera":"https://new.test/live","snapshot_url":"rtsp://camera.test/live"}),
    )
    .await;
}
