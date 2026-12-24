//! What the card is told when a printer goes quiet, comes back, or resumes (#89, Event
//! workflows), against a fake Moonraker whose answers the test changes.

use std::sync::Arc;
use std::sync::Mutex;
use std::time::Duration;

use axum::extract::State;
use axum::response::IntoResponse;
use axum::routing::get;
use common::App;
use serde_json::Value;
use serde_json::json;

#[path = "common/mod.rs"]
mod anonymous;
use anonymous::equipment as common;

/// The fake's print state and bed temperature. `None` means it does not answer.
type Printer = Arc<Mutex<Option<(&'static str, f64)>>>;

async fn fake_moonraker(printer: Printer) -> String {
    let router = axum::Router::new()
        .route(
            "/server/info",
            get(|| async {
                axum::Json(json!({"result": {"klippy_state": "ready", "components": []}}))
            }),
        )
        .route(
            "/printer/objects/list",
            get(|| async {
                axum::Json(json!({"result": {"objects": ["print_stats", "virtual_sdcard", "heater_bed"]}}))
            }),
        )
        .route(
            "/printer/objects/query",
            get(|State(printer): State<Printer>| async move {
                let Some((state, bed)) = *printer.lock().unwrap() else {
                    return axum::http::StatusCode::SERVICE_UNAVAILABLE.into_response();
                };
                axum::Json(json!({"result": {"status": {
                    "print_stats": {"state": state, "filename": "bracket.gcode", "print_duration": 600.0},
                    "virtual_sdcard": {"progress": 0.42},
                    "heater_bed": {"temperature": bed, "target": 60.0}
                }}}))
                .into_response()
            }),
        )
        .with_state(printer);
    common::serve_fake(router).await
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

async fn bench(printer: &Printer) -> (common::Database, App) {
    let address = fake_moonraker(printer.clone()).await;
    let db = common::database().await;
    let app = common::serve(&db).await;
    let created = common::client()
        .post(format!("{}/api/printers", app.url))
        .json(&json!({"name": "U1", "address": address, "model": "snapmaker-u1"}))
        .send()
        .await
        .unwrap();
    assert!(created.status().is_success());
    (db, app)
}

#[tokio::test]
async fn a_printer_that_goes_quiet_keeps_its_last_job_and_readings_and_says_how_long_it_was_gone() {
    let printer: Printer = Arc::new(Mutex::new(Some(("printing", 59.0))));
    let (_db, app) = bench(&printer).await;
    let seen = until(&app, |printer| printer["bed_temp"] == 59.0).await;
    assert_eq!(seen["offline_since"], Value::Null);

    *printer.lock().unwrap() = None;
    let gone = until(&app, |printer| printer["status"] == "unavailable").await;
    assert_eq!(gone["job_state"], "printing");
    assert_eq!(gone["job_name"], "bracket.gcode");
    assert_eq!(gone["job_progress"], 0.42);
    assert_eq!(gone["bed_temp"], 59.0, "the last reading stays, timed");
    assert!(
        gone["offline_since"].is_f64(),
        "when it was last seen: {gone}"
    );
    assert_eq!(gone["offline_for"], Value::Null);

    *printer.lock().unwrap() = Some(("printing", 60.0));
    let back = until(&app, |printer| printer["status"] == "connected").await;
    assert_eq!(back["offline_since"], Value::Null);
    let gone_for = back["offline_for"].as_f64().expect("how long it was gone");
    assert!(gone_for >= 0.0, "{back}");
}

#[tokio::test]
async fn a_paused_job_says_when_it_paused_and_a_resumed_one_how_long_it_was_paused() {
    let printer: Printer = Arc::new(Mutex::new(Some(("printing", 60.0))));
    let (_db, app) = bench(&printer).await;
    // The job's start is when Prism3D first saw it, once its job record is open.
    let printing = until(&app, |printer| printer["job_started_at"].is_f64()).await;
    assert_eq!(printing["paused_at"], Value::Null);

    *printer.lock().unwrap() = Some(("paused", 60.0));
    let paused = until(&app, |printer| printer["job_state"] == "paused").await;
    assert_eq!(paused["resumed_at"], Value::Null);
    let paused_at = paused["paused_at"].as_f64().expect("when it paused");
    assert!(paused_at >= printing["job_started_at"].as_f64().unwrap());

    *printer.lock().unwrap() = Some(("printing", 60.0));
    let resumed = until(&app, |printer| printer["job_state"] == "printing").await;
    assert!(resumed["resumed_at"].is_f64(), "{resumed}");
    assert_eq!(resumed["paused_at"], Value::Null, "only while paused");
    assert!(
        resumed["paused_for"]
            .as_f64()
            .is_some_and(|paused| paused >= 0.0)
    );

    // Paused again, it is no longer just resumed.
    *printer.lock().unwrap() = Some(("paused", 60.0));
    let again = until(&app, |printer| printer["job_state"] == "paused").await;
    assert_eq!(again["resumed_at"], Value::Null);
}

#[tokio::test]
async fn a_job_that_ends_while_the_printer_is_quiet_has_no_end_time() {
    let printer: Printer = Arc::new(Mutex::new(Some(("printing", 60.0))));
    let (_db, app) = bench(&printer).await;
    until(&app, |printer| printer["job_state"] == "printing").await;

    *printer.lock().unwrap() = None;
    until(&app, |printer| printer["status"] == "unavailable").await;
    *printer.lock().unwrap() = Some(("complete", 60.0));
    let ended = until(&app, |printer| printer["job_state"] == "complete").await;
    until(&app, |printer| printer["job_started_at"].is_null()).await;
    assert_eq!(
        ended["job_ended_at"],
        Value::Null,
        "Prism3D did not see when it ended"
    );
}

#[tokio::test]
async fn a_pause_first_seen_after_an_outage_is_not_timed_from_an_earlier_pause() {
    let printer: Printer = Arc::new(Mutex::new(Some(("printing", 60.0))));
    let (_db, app) = bench(&printer).await;
    until(&app, |printer| printer["job_state"] == "printing").await;
    *printer.lock().unwrap() = Some(("paused", 60.0));
    until(&app, |printer| printer["job_state"] == "paused").await;
    *printer.lock().unwrap() = Some(("printing", 60.0));
    until(&app, |printer| printer["resumed_at"].is_f64()).await;

    // It pauses while Prism3D cannot reach it, and resumes after it answers again.
    *printer.lock().unwrap() = None;
    until(&app, |printer| printer["status"] == "unavailable").await;
    *printer.lock().unwrap() = Some(("paused", 60.0));
    let paused = until(&app, |printer| printer["job_state"] == "paused").await;
    assert_eq!(paused["paused_at"], Value::Null, "{paused}");
    *printer.lock().unwrap() = Some(("printing", 60.0));
    let resumed = until(&app, |printer| printer["job_state"] == "printing").await;
    assert_eq!(resumed["paused_for"], Value::Null, "{resumed}");
}

#[tokio::test]
async fn a_resume_first_seen_after_an_outage_is_not_said_to_have_just_happened() {
    let printer: Printer = Arc::new(Mutex::new(Some(("printing", 60.0))));
    let (_db, app) = bench(&printer).await;
    until(&app, |printer| printer["job_state"] == "printing").await;
    *printer.lock().unwrap() = Some(("paused", 60.0));
    until(&app, |printer| printer["job_state"] == "paused").await;
    *printer.lock().unwrap() = Some(("printing", 60.0));
    until(&app, |printer| printer["resumed_at"].is_f64()).await;
    *printer.lock().unwrap() = Some(("paused", 60.0));
    until(&app, |printer| printer["job_state"] == "paused").await;

    // It resumes while Prism3D cannot reach it.
    *printer.lock().unwrap() = None;
    until(&app, |printer| printer["status"] == "unavailable").await;
    *printer.lock().unwrap() = Some(("printing", 60.0));
    let back = until(&app, |printer| printer["job_state"] == "printing").await;
    assert_eq!(back["resumed_at"], Value::Null, "{back}");
    assert_eq!(back["paused_for"], Value::Null, "{back}");
}

#[tokio::test]
async fn a_pause_first_seen_after_an_outage_is_not_timed_from_another_jobs_pause() {
    let printer: Printer = Arc::new(Mutex::new(Some(("printing", 60.0))));
    let (db, app) = bench(&printer).await;
    until(&app, |printer| printer["job_state"] == "printing").await;
    *printer.lock().unwrap() = Some(("paused", 60.0));
    until(&app, |printer| printer["paused_at"].is_f64()).await;

    // While Prism3D cannot reach it, the paused job is replaced by another that is also paused.
    *printer.lock().unwrap() = None;
    until(&app, |printer| printer["status"] == "unavailable").await;
    machines_sql!(
        &db.pool,
        sqlx::query("update printers set job_name = 'earlier.gcode'"),
        execute
    )
    .unwrap();
    *printer.lock().unwrap() = Some(("paused", 60.0));
    let paused = until(&app, |printer| printer["status"] == "connected").await;
    assert_eq!(paused["job_name"], "bracket.gcode");
    assert_eq!(paused["paused_at"], Value::Null, "{paused}");
}

#[tokio::test]
async fn a_job_is_not_given_the_start_of_another_open_job() {
    let printer: Printer = Arc::new(Mutex::new(Some(("printing", 60.0))));
    let (db, app) = bench(&printer).await;
    until(&app, |printer| printer["job_started_at"].is_f64()).await;
    // The open job record is still the one before the job the printer now reports.
    machines_sql!(
        &db.pool,
        sqlx::query("update jobs set name = 'earlier.gcode' where ended_at is null"),
        execute
    )
    .unwrap();
    assert_eq!(listed(&app).await["job_started_at"], Value::Null);
}
