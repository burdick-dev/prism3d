//! What is on a printer's plate after a job: when Prism3D saw the job end, and Plate cleared.

#[path = "common/mod.rs"]
mod anonymous;
use anonymous::equipment as common;

use std::sync::Arc;
use std::sync::Mutex;

use axum::extract::State;
use axum::routing::get;
use common::App;
use common::database;
use serde_json::Value;
use serde_json::json;

/// A Moonraker whose job is in the state a test sets.
#[derive(Clone)]
struct Printer(Arc<Mutex<&'static str>>);

impl Printer {
    fn set(&self, state: &'static str) {
        *self.0.lock().unwrap() = state;
    }
}

fn moonraker(printer: Printer) -> axum::Router {
    axum::Router::new()
        .route(
            "/server/info",
            get(|| async { axum::Json(json!({"result": {"components": ["database"]}})) }),
        )
        .route(
            "/printer/objects/list",
            get(|| async {
                let objects = ["print_stats", "virtual_sdcard", "extruder", "heater_bed"];
                axum::Json(json!({"result": {"objects": objects}}))
            }),
        )
        .route(
            "/printer/objects/query",
            get(|State(printer): State<Printer>| async move {
                let state = *printer.0.lock().unwrap();
                axum::Json(json!({"result": {"status": {
                    "print_stats": {"state": state, "filename": "bracket.gcode", "print_duration": 2700.0},
                    "virtual_sdcard": {"progress": 0.42},
                    "extruder": {"temperature": 210.0},
                    "heater_bed": {"temperature": 60.0}
                }}}))
            }),
        )
        .with_state(printer)
}

async fn workshop(db: &common::Database, printer: &Printer) -> (App, String) {
    let address = common::serve_fake(moonraker(printer.clone())).await;
    let app = common::serve(&db.pool).await;
    let created: Value = reqwest::Client::new()
        .post(format!("{}/api/printers", app.url))
        .json(&json!({"name": "Voron", "address": address}))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    (app, created["id"].as_str().unwrap().to_string())
}

/// The printer as the workshop screen sees it, once `ready` holds.
async fn listed_when(app: &App, ready: impl Fn(&Value) -> bool) -> Value {
    for _ in 0..60 {
        let printers: Value = reqwest::get(format!("{}/api/printers", app.url))
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        if ready(&printers[0]) {
            return printers[0].clone();
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    panic!("the printer never reached the expected state");
}

async fn clear(app: &App, id: &str, ended_at: &Value) -> reqwest::StatusCode {
    reqwest::Client::new()
        .post(format!("{}/api/printers/{id}/plate-cleared", app.url))
        .json(&json!({ "ended_at": ended_at }))
        .send()
        .await
        .unwrap()
        .status()
}

#[tokio::test]
async fn a_job_seen_ending_is_timed_and_its_plate_waits_to_be_cleared_until_the_next_job() {
    let db = database().await;
    let printer = Printer(Arc::new(Mutex::new("printing")));
    let (app, id) = workshop(&db, &printer).await;
    listed_when(&app, |shown| shown["job_state"] == "printing").await;
    assert_eq!(
        clear(&app, &id, &Value::Null).await,
        reqwest::StatusCode::CONFLICT,
        "nothing has ended yet"
    );

    printer.set("cancelled");
    let stopped = listed_when(&app, |shown| shown["job_state"] == "cancelled").await;
    assert!(
        stopped["job_ended_at"].as_f64().is_some(),
        "the end was seen"
    );
    assert_eq!(stopped["plate_cleared"], false);

    let ended = &stopped["job_ended_at"];
    let earlier = json!(ended.as_f64().unwrap() - 60.0);
    assert_eq!(
        clear(&app, &id, &earlier).await,
        reqwest::StatusCode::CONFLICT,
        "a request for another ended job"
    );
    let form = reqwest::Client::new()
        .post(format!("{}/api/printers/{id}/plate-cleared", app.url))
        .form(&[("ended_at", "")])
        .send()
        .await
        .unwrap();
    assert!(form.status().is_client_error(), "a form post is refused");
    let keyless = reqwest::Client::new()
        .post(format!("{}/api/printers/{id}/plate-cleared", app.url))
        .json(&json!({}))
        .send()
        .await
        .unwrap();
    assert_eq!(
        keyless.status(),
        reqwest::StatusCode::UNPROCESSABLE_ENTITY,
        "a body without ended_at is refused, not read as null"
    );
    assert_eq!(
        listed_when(&app, |shown| shown["job_state"] == "cancelled").await["plate_cleared"],
        false
    );

    assert_eq!(
        clear(&app, &id, ended).await,
        reqwest::StatusCode::NO_CONTENT
    );
    let cleared = listed_when(&app, |shown| shown["plate_cleared"] == true).await;
    assert_eq!(cleared["job_ended_at"], stopped["job_ended_at"]);

    printer.set("printing");
    let next = listed_when(&app, |shown| shown["job_state"] == "printing").await;
    assert_eq!(next["plate_cleared"], false);
    assert!(next["job_ended_at"].is_null());
}

#[tokio::test]
async fn a_job_that_had_ended_before_prism3d_saw_it_has_no_end_time() {
    let db = database().await;
    let printer = Printer(Arc::new(Mutex::new("complete")));
    let (app, id) = workshop(&db, &printer).await;
    let finished = listed_when(&app, |shown| shown["job_state"] == "complete").await;
    assert!(finished["job_ended_at"].is_null());
    assert_eq!(finished["plate_cleared"], false);
    assert_eq!(
        clear(&app, &id, &Value::Null).await,
        reqwest::StatusCode::NO_CONTENT,
        "an end Prism3D did not see is matched as null"
    );
}

#[tokio::test]
async fn an_unknown_printer_cannot_have_its_plate_cleared() {
    let db = database().await;
    let app = common::serve(&db.pool).await;
    let unknown = uuid::Uuid::new_v4().to_string();
    assert_eq!(
        clear(&app, &unknown, &Value::Null).await,
        reqwest::StatusCode::NOT_FOUND
    );
}
