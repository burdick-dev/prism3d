//! The slicer's plate image for the current job (#7), from a fake Moonraker's file metadata.

use std::sync::Arc;
use std::sync::Mutex;
use std::time::Duration;

use axum::extract::Query;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::routing::get;
use common::App;
use serde_json::Value;
use serde_json::json;

mod common;

const LARGE: &[u8] = b"\x89PNG\r\n\x1a\nlarge";
const SMALL: &[u8] = b"\x89PNG\r\n\x1a\nsmall";

/// The fake's print state and file. The file sits in a folder, as a slicer's upload can.
type Print = Arc<Mutex<(&'static str, &'static str)>>;

async fn fake_moonraker(print: Print) -> String {
    let router = axum::Router::new()
        .route(
            "/server/info",
            get(|| async { axum::Json(json!({"result": {"klippy_state": "ready", "components": []}})) }),
        )
        .route(
            "/printer/objects/query",
            get(|State(print): State<Print>| async move {
                let (state, file) = *print.lock().unwrap();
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
                    Some("parts/notes.gcode") => axum::Json(json!({"result": {"thumbnails": [
                        {"width": 300, "height": 300, "relative_path": ".thumbs/notes.png"}
                    ]}}))
                    .into_response(),
                    _ => StatusCode::NOT_FOUND.into_response(),
                }
            }),
        )
        .route("/server/files/gcodes/parts/.thumbs/bracket-300x300.png", get(|| async { LARGE }))
        .route("/server/files/gcodes/parts/.thumbs/bracket-32x32.png", get(|| async { SMALL }))
        .route(
            "/server/files/gcodes/parts/.thumbs/notes.png",
            get(|| async { "<svg onload=alert(1)>" }),
        )
        .with_state(print);
    common::serve_fake(router).await
}

async fn bench(print: Print) -> (common::Database, App, String) {
    let address = fake_moonraker(print).await;
    let db = common::database().await;
    let app = common::serve(&db.pool).await;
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

async fn plate_image(app: &App, id: &str) -> reqwest::Response {
    common::client()
        .get(format!("{}/api/printers/{id}/plate-image", app.url))
        .send()
        .await
        .unwrap()
}

#[tokio::test]
async fn a_printing_job_serves_the_slicers_largest_thumbnail_until_the_printer_is_idle() {
    let print: Print = Arc::new(Mutex::new(("printing", "parts/bracket.gcode")));
    let (_db, app, id) = bench(print.clone()).await;
    until_plate_image(&app, json!("parts/bracket.gcode")).await;

    let served = plate_image(&app, &id).await;
    assert_eq!(served.status(), 200);
    assert_eq!(served.headers()["content-type"], "image/png");
    assert_eq!(served.headers()["x-content-type-options"], "nosniff");
    assert_eq!(served.bytes().await.unwrap().as_ref(), LARGE);

    // An ended job keeps its image while the card shows it.
    *print.lock().unwrap() = ("complete", "parts/bracket.gcode");
    until_listed(&app, "job_state", json!("complete")).await;
    assert_eq!(plate_image(&app, &id).await.status(), 200);

    *print.lock().unwrap() = ("standby", "");
    until_plate_image(&app, Value::Null).await;
    assert_eq!(plate_image(&app, &id).await.status(), 404);
}

#[tokio::test]
async fn a_thumbnail_that_is_not_an_image_is_not_served() {
    let print: Print = Arc::new(Mutex::new(("printing", "parts/bracket.gcode")));
    let (_db, app, id) = bench(print.clone()).await;
    until_plate_image(&app, json!("parts/bracket.gcode")).await;
    // The next job's thumbnail is not a PNG or JPEG, so it has no image, not the last job's.
    *print.lock().unwrap() = ("printing", "parts/notes.gcode");
    until_plate_image(&app, Value::Null).await;
    assert_eq!(plate_image(&app, &id).await.status(), 404);
}
