//! The finish photo (#7): a fake Moonraker printer in its last stretch, watched by a fake MJPEG
//! camera, finishes its job, and the job's newest photo is kept as its finish photo.
//!
//! The camera closes between photos here, so each photo opens it again and shows which open it
//! came from: the first photo taken is never the one kept once another has been.

use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering;
use std::time::Duration;

use axum::extract::State;
use axum::routing::get;
use common::App;
use futures::StreamExt;
use serde_json::Value;
use serde_json::json;

#[path = "common/mod.rs"]
mod anonymous;
use anonymous::equipment as common;

/// The picture the camera shows the `open`th time it is opened.
fn photo(open: usize) -> Vec<u8> {
    let mut photo = b"\xff\xd8\xff".to_vec();
    photo.extend_from_slice(format!(" photo {open} of the lid ").as_bytes());
    photo.extend_from_slice(b"\xff\xd9");
    photo
}

/// The fake's print state and how much of it is done.
type Print = Arc<Mutex<(&'static str, f64)>>;

async fn fake_moonraker(print: Print) -> String {
    let router = axum::Router::new()
        .route(
            "/server/info",
            get(|| async { axum::Json(json!({"result": {"klippy_state": "ready", "components": []}})) }),
        )
        .route(
            "/printer/objects/query",
            get(|State(print): State<Print>| async move {
                let (state, done) = *print.lock().unwrap();
                axum::Json(json!({"result": {"status": {
                    "print_stats": {"state": state, "filename": "lid.gcode", "print_duration": 600.0},
                    "virtual_sdcard": {"progress": done}
                }}}))
            }),
        )
        .with_state(print);
    common::serve_fake(router).await
}

/// A fake MJPEG camera that counts the times it is opened, and shows each open's own picture.
async fn camera(opened: Arc<AtomicUsize>) -> String {
    let stream = |State(opened): State<Arc<AtomicUsize>>| async move {
        let open = opened.fetch_add(1, Ordering::SeqCst) + 1;
        let parts = futures::stream::repeat_with(move || {
            let mut part = b"--cam\r\nContent-Type: image/jpeg\r\n\r\n".to_vec();
            part.extend_from_slice(&photo(open));
            part.extend_from_slice(b"\r\n");
            Ok::<_, std::convert::Infallible>(part)
        })
        .then(|part| async {
            tokio::time::sleep(Duration::from_millis(50)).await;
            part
        });
        axum::response::Response::builder()
            .header("content-type", "multipart/x-mixed-replace; boundary=cam")
            .body(axum::body::Body::from_stream(parts))
            .unwrap()
    };
    common::serve_fake(
        axum::Router::new()
            .route("/stream", get(stream))
            .with_state(opened),
    )
    .await
}

async fn listed(app: &App) -> Value {
    let printers: Value = common::client()
        .get(format!("{}/api/printers", app.url))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    printers[0].clone()
}

async fn until(app: &App, ready: impl Fn(&Value) -> bool) -> Value {
    for _ in 0..200 {
        let printer = listed(app).await;
        if ready(&printer) {
            return printer;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("the printer never got there: {}", listed(app).await);
}

async fn camera_with_still(
    count: Arc<AtomicUsize>,
    opened: Arc<AtomicUsize>,
) -> std::net::SocketAddr {
    let routes = axum::Router::new()
        .route(
            "/live",
            get(move || async move {
                opened.fetch_add(1, Ordering::SeqCst);
                "not the requested camera"
            }),
        )
        .route(
            "/frame",
            get(move |headers: axum::http::HeaderMap| async move {
                assert!(!headers.contains_key("authorization"));
                count.fetch_add(1, Ordering::SeqCst);
                let mut jpeg = Vec::new();
                jpeg_encoder::Encoder::new(&mut jpeg, 85)
                    .encode(&[90; 20 * 12 * 3], 20, 12, jpeg_encoder::ColorType::Rgb)
                    .unwrap();
                ([("content-type", "image/jpeg")], jpeg)
            }),
        );
    common::serve_fake(routes).await.parse().unwrap()
}

async fn printing_with_still() -> (common::Database, App, Print, Arc<AtomicUsize>) {
    let print: Print = Arc::new(Mutex::new(("printing", 0.98)));
    let address = fake_moonraker(print.clone()).await;
    let stills = Arc::new(AtomicUsize::new(0));
    let streams = Arc::new(AtomicUsize::new(0));
    let camera = camera_with_still(stills.clone(), streams.clone()).await;
    let db = common::database().await;
    let options = common::Options {
        sessions: prism3d::Sessions::new(Duration::from_millis(50))
            .photographing_every(Duration::from_millis(100)),
        cameras: prism3d::Cameras::with_fixture(Duration::from_secs(10), camera),
        ..common::Options::default()
    };
    let app = common::serve_with(&db, options).await;
    let port = camera.port();
    let created = common::client()
        .post(format!("{}/api/printers", app.url))
        .json(
            &json!({"name":"U1","model":"snapmaker-u1","address":address,
            "camera":format!("http://maker:fixture@camera.invalid:{port}/live"),
            "snapshot_url":format!("http://camera.invalid:{port}/frame")}),
        )
        .send()
        .await
        .unwrap();
    assert_eq!(created.status(), 201);
    let printer = until(&app, |_| stills.load(Ordering::SeqCst) >= 2).await;
    assert_eq!(printer["camera"]["kind"], "mjpeg");
    (db, app, print, streams)
}

#[tokio::test]
async fn disabling_the_camera_discards_an_already_taken_finish_candidate() {
    let (db, app, print, _) = printing_with_still().await;
    let printer = listed(&app).await;
    let id = printer["id"].as_str().unwrap();
    let response = common::client()
        .post(format!("{}/api/printers/{id}", app.url))
        .json(&json!({"name":"U1","model":"snapmaker-u1","address":printer["address"],"camera_source":"disabled"}))
        .send().await.unwrap();
    assert_eq!(response.status(), 204);
    *print.lock().unwrap() = ("complete", 1.0);
    until(&app, |p| p["job_state"] == "complete").await;
    // The first complete poll is visible just before the session publishes.
    // Wait for its successor to prove that publication has finished.
    wait_for_next_poll(&db).await;
    assert!(listed(&app).await["finish_photo"].is_null());
}

#[tokio::test]
async fn the_separate_jpeg_endpoint_supplies_finish_photos_without_opening_video() {
    let (_db, app, print, streams) = printing_with_still().await;
    *print.lock().unwrap() = ("complete", 1.0);
    let done = until(&app, |p| p["finish_photo"].is_string()).await;
    let url = format!(
        "{}/api/printers/{}/finish-photo?image={}",
        app.url,
        done["id"].as_str().unwrap(),
        done["finish_photo"].as_str().unwrap()
    );
    let bytes = common::client()
        .get(url)
        .send()
        .await
        .unwrap()
        .bytes()
        .await
        .unwrap();
    assert_eq!(image::load_from_memory(&bytes).unwrap().width(), 20);
    assert_eq!(streams.load(Ordering::SeqCst), 0);
}

async fn wait_for_next_poll(db: &common::Database) {
    let seen = || async {
        machines_sql!(
            &db.pool,
            sqlx::query_scalar::<_, chrono::DateTime<chrono::Utc>>("select seen_at from printers"),
            fetch_one
        )
    };
    let first = seen().await.unwrap();
    tokio::time::timeout(Duration::from_secs(5), async {
        while seen().await.unwrap() == first {
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn a_finished_job_keeps_the_newest_photo_of_its_last_stretch() {
    let print: Print = Arc::new(Mutex::new(("printing", 0.5)));
    let address = fake_moonraker(print.clone()).await;
    let opened = Arc::new(AtomicUsize::new(0));
    let camera: std::net::SocketAddr = camera(opened.clone()).await.parse().unwrap();
    let db = common::database().await;
    let options = common::Options {
        sessions: prism3d::Sessions::new(Duration::from_millis(50))
            .photographing_every(Duration::from_millis(100)),
        cameras: prism3d::Cameras::with_fixture(Duration::ZERO, camera),
        ..common::Options::default()
    };
    let app = common::serve_with(&db, options).await;
    let body = json!({"name": "U1", "address": address, "model": "snapmaker-u1"});
    let created: Value = common::client()
        .post(format!("{}/api/printers", app.url))
        .json(&body)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let id = created["id"].as_str().unwrap().to_string();
    let mut edited = body.clone();
    edited["camera"] = json!(format!("http://camera.invalid:{}/stream", camera.port()));
    let saved = common::client()
        .post(format!("{}/api/printers/{id}", app.url))
        .json(&edited)
        .send()
        .await
        .unwrap();
    assert_eq!(saved.status(), 204);

    // Halfway through, the camera is left alone.
    until(&app, |printer| printer["job_progress"] == 0.5).await;
    assert_eq!(opened.load(Ordering::SeqCst), 0);

    // In the last stretch, a photo is taken now and then, and the camera let go between them.
    // A third photo starts only once the second is taken, so the second is in hand.
    print.lock().unwrap().1 = 0.98;
    for _ in 0..200 {
        if opened.load(Ordering::SeqCst) > 2 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert!(
        opened.load(Ordering::SeqCst) > 2,
        "a third photo was never taken in the last stretch"
    );
    assert_eq!(listed(&app).await["finish_photo"], Value::Null);

    *print.lock().unwrap() = ("complete", 1.0);
    let printer = until(&app, |printer| printer["finish_photo"].is_string()).await;
    let url = format!(
        "{}/api/printers/{id}/finish-photo?image={}",
        app.url,
        printer["finish_photo"].as_str().unwrap()
    );
    let served = common::client().get(url).send().await.unwrap();
    assert_eq!(served.status(), 200);
    assert_eq!(served.headers()["content-type"], "image/jpeg");
    assert_eq!(served.headers()["cache-control"], "no-store");
    let kept = served.bytes().await.unwrap();
    let newest = opened.load(Ordering::SeqCst);
    assert!(
        (2..=newest).any(|open| kept.as_ref() == photo(open)),
        "the kept photo is not one taken after the first: {kept:?}"
    );

    // A reprint of the same file drops it before it is listed as printing.
    *print.lock().unwrap() = ("printing", 0.1);
    let printer = until(&app, |printer| printer["job_state"] == "printing").await;
    assert_eq!(printer["finish_photo"], Value::Null);
}
