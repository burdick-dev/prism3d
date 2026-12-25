//! The slicer's plate image for the current job (#7), from a fake Moonraker's file metadata.

use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering;
use std::time::Duration;

use axum::extract::Query;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::routing::get;
use axum::routing::post;
use common::App;
use serde_json::Value;
use serde_json::json;
use tokio::sync::Barrier;

#[path = "common/mod.rs"]
mod anonymous;
use anonymous::equipment as common;

const LARGE: &[u8] = b"\x89PNG\r\n\x1a\nlarge";
const SMALL: &[u8] = b"\x89PNG\r\n\x1a\nsmall";

/// The fake can pause one poll before answering with the next job.
struct Print {
    job: (&'static str, &'static str),
    pause: Option<Arc<Barrier>>,
    hold_image: Option<Arc<Barrier>>,
}

impl Print {
    fn printing(file: &'static str) -> Arc<Mutex<Self>> {
        Arc::new(Mutex::new(Self {
            job: ("printing", file),
            pause: None,
            hold_image: None,
        }))
    }
}

/// How many times the fake was asked for the flaky thumbnail, which fails the first time.
static FLAKY: AtomicUsize = AtomicUsize::new(0);

/// How many pieces of the huge thumbnail the fake has handed over, across every request.
static HUGE_SENT: AtomicUsize = AtomicUsize::new(0);
/// How many pieces one huge thumbnail is: 256 MiB, far past what a plate image may be.
const HUGE_PIECES: usize = 4096;

/// More than a plate image may be, sent in pieces with no length given up front.
fn huge() -> axum::body::Body {
    let mut first = b"\x89PNG\r\n\x1a\n".to_vec();
    first.resize(64 * 1024, 0);
    let pieces = std::iter::once(first)
        .chain(std::iter::repeat_n(vec![0_u8; 64 * 1024], HUGE_PIECES - 1))
        .map(|piece| {
            HUGE_SENT.fetch_add(1, Ordering::SeqCst);
            Ok::<_, std::convert::Infallible>(axum::body::Bytes::from(piece))
        });
    axum::body::Body::from_stream(futures::stream::iter(pieces))
}

async fn fake_moonraker(print: Arc<Mutex<Print>>) -> String {
    let router = axum::Router::new()
        .route(
            "/server/info",
            get(|| async { axum::Json(json!({"result": {"klippy_state": "ready", "components": []}})) }),
        )
        .route(
            "/printer/objects/query",
            get(|State(print): State<Arc<Mutex<Print>>>| async move {
                let pause = print.lock().unwrap().pause.take();
                if let Some(pause) = pause {
                    pause.wait().await;
                    pause.wait().await;
                }
                let (state, file) = print.lock().unwrap().job;
                axum::Json(json!({"result": {"status": {
                    "print_stats": {"state": state, "filename": file, "print_duration": 60.0},
                    "virtual_sdcard": {"progress": 0.5}
                }}}))
            }),
        )
        .route(
            "/server/files/metadata",
            get(|Query(query): Query<std::collections::HashMap<String, String>>| async move {
                match query.get("filename").map(String::as_str) {
                    Some("parts/bracket.gcode") => axum::Json(json!({"result": {"thumbnails": [
                        {"width": 32, "height": 32, "size": 9, "relative_path": ".thumbs/bracket-32x32.png"},
                        {"width": 300, "height": 300, "size": 13, "relative_path": ".thumbs/bracket-300x300.png"}
                    ]}}))
                    .into_response(),
                    Some(name @ ("parts/notes.gcode" | "parts/huge.gcode" | "parts/flaky.gcode")) => {
                        let thumb = name.trim_start_matches("parts/").replace(".gcode", ".png");
                        axum::Json(json!({"result": {"thumbnails": [
                            {"width": 300, "height": 300, "relative_path": format!(".thumbs/{thumb}")}
                        ]}}))
                        .into_response()
                    }
                    _ => StatusCode::NOT_FOUND.into_response(),
                }
            }),
        )
        .route("/printer/print/pause", post(|| async { StatusCode::OK }))
        .route(
            "/server/files/gcodes/parts/.thumbs/bracket-300x300.png",
            get(|State(print): State<Arc<Mutex<Print>>>| async move {
                let hold = print.lock().unwrap().hold_image.clone();
                if let Some(hold) = hold {
                    hold.wait().await;
                    // Keep the request open until the session cancels it to send a control.
                    std::future::pending::<()>().await;
                }
                LARGE
            }),
        )
        .route("/server/files/gcodes/parts/.thumbs/bracket-32x32.png", get(|| async { SMALL }))
        .route(
            "/server/files/gcodes/parts/.thumbs/notes.png",
            get(|| async { "<svg onload=alert(1)>" }),
        )
        .route("/server/files/gcodes/parts/.thumbs/huge.png", get(|| async { huge() }))
        .route(
            "/server/files/gcodes/parts/.thumbs/flaky.png",
            get(|| async {
                match FLAKY.fetch_add(1, Ordering::SeqCst) {
                    0 => StatusCode::SERVICE_UNAVAILABLE.into_response(),
                    _ => LARGE.into_response(),
                }
            }),
        )
        .with_state(print);
    common::serve_fake(router).await
}

async fn bench(print: Arc<Mutex<Print>>) -> (common::Database, App, String) {
    let address = fake_moonraker(print).await;
    let db = common::database().await;
    let app = common::serve(&db).await;
    let created: Value = common::client()
        .post(format!("{}/api/printers", app.url))
        .json(&json!({ "name": "Bench U1", "address": address, "model": "snapmaker-u1" }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let id = created["id"].as_str().unwrap().to_string();
    (db, app, id)
}

/// Waits until the listed printer's `plate_image` is `want`.
async fn until_plate_image(app: &App, want: Value) {
    until_listed(app, "plate_image", want).await;
}

/// Waits until the listed printer's `field` is `want`.
async fn until_listed(app: &App, field: &str, want: Value) {
    let mut seen = Value::Null;
    for _ in 0..200 {
        let printers: Value = common::client()
            .get(format!("{}/api/printers", app.url))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        seen = printers[0][field].clone();
        if seen == want {
            return;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("{field} was {seen}, not {want}");
}

/// Waits until the listed printer has a plate image, and gives its key.
async fn until_image_key(app: &App) -> String {
    for _ in 0..200 {
        let printers: Value = common::client()
            .get(format!("{}/api/printers", app.url))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        if let Some(key) = printers[0]["plate_image"].as_str() {
            return key.to_string();
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("the printer never had a plate image");
}

async fn plate_image(app: &App, id: &str, key: &str) -> reqwest::Response {
    common::client()
        .get(format!(
            "{}/api/printers/{id}/plate-image?image={key}",
            app.url
        ))
        .send()
        .await
        .unwrap()
}

/// Wait for a fresh poll so the lock can't strand the previous poll in `Session::saved`.
async fn change_before_cleanup<'a>(
    app: &'a App,
    print: &Mutex<Print>,
    job: (&'static str, &'static str),
) -> tokio::sync::MutexGuard<'a, ()> {
    let pause = Arc::new(Barrier::new(2));
    print.lock().unwrap().pause = Some(pause.clone());
    tokio::time::timeout(Duration::from_secs(5), pause.wait())
        .await
        .expect("the session should poll again");
    let gate = app.state.printer.sessions().configuration().lock().await;
    print.lock().unwrap().job = job;
    pause.wait().await;
    gate
}

#[tokio::test]
async fn a_printing_job_serves_the_slicers_largest_thumbnail_until_the_printer_is_idle() {
    let print = Print::printing("parts/bracket.gcode");
    let (_db, app, id) = bench(print.clone()).await;
    let key = until_image_key(&app).await;

    let served = plate_image(&app, &id, &key).await;
    assert_eq!(served.status(), 200);
    assert_eq!(served.headers()["content-type"], "image/png");
    assert_eq!(served.headers()["x-content-type-options"], "nosniff");
    assert_eq!(served.headers()["cache-control"], "no-store");
    assert_eq!(served.bytes().await.unwrap().as_ref(), LARGE);
    // An address only ever gets its own image.
    assert_eq!(plate_image(&app, &id, "another").await.status(), 404);

    // An ended job keeps its image while the card shows it.
    print.lock().unwrap().job = ("complete", "parts/bracket.gcode");
    until_listed(&app, "job_state", json!("complete")).await;
    assert_eq!(plate_image(&app, &id, &key).await.status(), 200);

    let _gate = change_before_cleanup(&app, &print, ("standby", "")).await;
    until_listed(&app, "job_state", json!("standby")).await;
    until_plate_image(&app, Value::Null).await;
    assert_eq!(plate_image(&app, &id, &key).await.status(), 404);
}

#[tokio::test]
async fn a_new_job_retires_the_old_image_before_fetching_its_own() {
    let print = Print::printing("parts/bracket.gcode");
    let (_db, app, id) = bench(print.clone()).await;
    let key = until_image_key(&app).await;
    let _gate = change_before_cleanup(&app, &print, ("printing", "parts/notes.gcode")).await;
    until_listed(&app, "job_name", json!("parts/notes.gcode")).await;
    assert_eq!(plate_image(&app, &id, &key).await.status(), 404);
}

#[tokio::test]
async fn controls_interrupt_the_download_without_exhausting_the_jobs_retries() {
    let print = Print::printing("parts/bracket.gcode");
    let hold = Arc::new(Barrier::new(2));
    print.lock().unwrap().hold_image = Some(hold.clone());
    let (_db, app, id) = bench(print.clone()).await;
    for interruption in 1..=3 {
        tokio::time::timeout(Duration::from_secs(5), hold.wait())
            .await
            .expect("the session should fetch the thumbnail");
        if interruption == 3 {
            print.lock().unwrap().hold_image = None;
        }
        let paused = common::client()
            .post(format!("{}/api/printers/{id}/controls", app.url))
            .json(&json!({"control": "pause"}))
            .send()
            .await
            .unwrap();
        assert_eq!(paused.status(), 204);
    }
    let key = until_image_key(&app).await;
    let served = plate_image(&app, &id, &key).await;
    assert_eq!(served.bytes().await.unwrap().as_ref(), LARGE);
}

#[tokio::test]
async fn a_thumbnail_that_is_not_an_image_is_not_served() {
    let print = Print::printing("parts/bracket.gcode");
    let (_db, app, _id) = bench(print.clone()).await;
    until_image_key(&app).await;
    // The next job's thumbnail is not a PNG or JPEG, so the card has no image for it, and the
    // last job's image is not shown beside it.
    print.lock().unwrap().job = ("printing", "parts/notes.gcode");
    until_listed(&app, "job_name", json!("parts/notes.gcode")).await;
    until_plate_image(&app, Value::Null).await;
}

#[tokio::test]
async fn a_thumbnail_too_large_to_be_a_plate_image_is_not_read_to_the_end() {
    let print = Print::printing("parts/huge.gcode");
    let (_db, app, _id) = bench(print.clone()).await;
    until_listed(&app, "job_name", json!("parts/huge.gcode")).await;
    print.lock().unwrap().job = ("printing", "parts/bracket.gcode");
    until_image_key(&app).await;
    // Each request was dropped soon after passing the limit, not read to its 256 MiB end.
    let sent = HUGE_SENT.load(Ordering::SeqCst);
    assert!(sent > 0, "the huge thumbnail was never asked for");
    assert!(sent < HUGE_PIECES, "{sent} pieces were read");
}

#[tokio::test]
async fn a_thumbnail_that_failed_once_is_asked_for_again() {
    let print = Print::printing("parts/flaky.gcode");
    let (_db, app, id) = bench(print).await;
    let key = until_image_key(&app).await;
    assert!(FLAKY.load(Ordering::SeqCst) >= 2);
    let served = plate_image(&app, &id, &key).await;
    assert_eq!(served.bytes().await.unwrap().as_ref(), LARGE);
}
