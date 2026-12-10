//! The finish photo (#7): a fake Moonraker printer in its last stretch, watched by a fake MJPEG
//! camera, finishes its job, and the job's newest photo is kept as its finish photo.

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

mod common;

const PHOTO: &[u8] = b"\xff\xd8\xff photo of the lid \xff\xd9";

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

/// A fake MJPEG camera that counts the times it is opened.
async fn camera(opened: Arc<AtomicUsize>) -> String {
    let stream = |State(opened): State<Arc<AtomicUsize>>| async move {
        opened.fetch_add(1, Ordering::SeqCst);
        let parts = futures::stream::repeat_with(|| {
            let mut part = b"--cam\r\nContent-Type: image/jpeg\r\n\r\n".to_vec();
            part.extend_from_slice(PHOTO);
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

#[tokio::test]
async fn a_finished_job_keeps_the_newest_photo_of_its_last_stretch() {
    let print: Print = Arc::new(Mutex::new(("printing", 0.5)));
    let address = fake_moonraker(print.clone()).await;
    let opened = Arc::new(AtomicUsize::new(0));
    let camera = camera(opened.clone()).await;
    let db = common::database().await;
    let app = common::serve(&db.pool).await;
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
    edited["camera"] = json!(format!("http://{camera}/stream"));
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

    print.lock().unwrap().1 = 0.98;
    for _ in 0..200 {
        if opened.load(Ordering::SeqCst) > 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert!(
        opened.load(Ordering::SeqCst) > 0,
        "no photo was taken in the last stretch"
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
    assert_eq!(served.bytes().await.unwrap().as_ref(), PHOTO);

    // The next print drops it.
    *print.lock().unwrap() = ("printing", 0.1);
    until(&app, |printer| printer["finish_photo"].is_null()).await;
}
