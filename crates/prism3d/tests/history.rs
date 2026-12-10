//! A printer's sampled readings, kept in Postgres as the panels' graphs fetch them (ADR 0013).

mod common;

use axum::routing::get;
use common::database;
use serde_json::Value;
use serde_json::json;

/// A Moonraker printing, with its nozzle at 210° on the way to 215° and its bed at 60°.
fn moonraker() -> axum::Router {
    axum::Router::new()
        .route(
            "/server/info",
            get(|| async { axum::Json(json!({"result": {"components": ["database"]}})) }),
        )
        .route(
            "/printer/objects/list",
            get(|| async {
                let objects = ["print_stats", "virtual_sdcard", "extruder", "heater_bed", "fan"];
                axum::Json(json!({"result": {"objects": objects}}))
            }),
        )
        .route(
            "/printer/objects/query",
            get(|| async {
                axum::Json(json!({"result": {"status": {
                    "print_stats": {"state": "printing", "filename": "bracket.gcode", "print_duration": 600.0},
                    "virtual_sdcard": {"progress": 0.5},
                    "extruder": {"temperature": 210.0, "target": 215.0},
                    "heater_bed": {"temperature": 60.0},
                    "fan": {"speed": 0.8}
                }}}))
            }),
        )
}

async fn add(app: &common::App, address: &str) -> String {
    let created: Value = reqwest::Client::new()
        .post(format!("{}/api/printers", app.url))
        .json(&json!({"name": "Voron", "address": address}))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    created["id"].as_str().unwrap().to_string()
}

async fn samples(db: &common::Database, id: &str) -> i64 {
    let id = uuid::Uuid::parse_str(id).unwrap();
    sqlx::query_scalar("select count(*) from readings where printer_id = $1")
        .bind(id)
        .fetch_one(&db.pool)
        .await
        .unwrap()
}

/// Waits for `done`, polling every 50 ms for up to 2 seconds.
async fn until(mut done: impl AsyncFnMut() -> bool) {
    for _ in 0..40 {
        if done().await {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    panic!("not done in time");
}

async fn history(app: &common::App, id: &str, query: &str) -> reqwest::Response {
    reqwest::get(format!("{}/api/printers/{id}/history?{query}", app.url))
        .await
        .unwrap()
}

#[tokio::test]
async fn each_reading_a_session_polls_is_kept_for_the_panels_graphs() {
    let db = database().await;
    let address = common::serve_fake(moonraker()).await;
    let app = common::serve(&db.pool).await;
    let id = add(&app, &address).await;

    let mut bed = Value::Null;
    for _ in 0..40 {
        bed = history(&app, &id, "series=bed&range=print")
            .await
            .json()
            .await
            .unwrap();
        // A poll can carry readings before it carries the job, so wait for both.
        if bed["job_started"].is_i64()
            && bed["points"]
                .as_array()
                .is_some_and(|points| !points.is_empty())
        {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert_eq!(bed["points"][0]["value"], 60.0);
    assert_eq!(bed["stats"]["max"], 60.0);
    let job_started = bed["job_started"].as_i64().expect("a current job");
    assert_eq!(bed["from"].as_i64(), Some(job_started));

    // History is noted as the poll arrives and the printer row is saved apart from it, so wait for
    // the saved toolheads rather than assume they landed first.
    let mut printers = Value::Null;
    for _ in 0..40 {
        printers = reqwest::get(format!("{}/api/printers", app.url))
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        if printers[0]["toolheads"][0]["label"].is_string() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    let label = printers[0]["toolheads"][0]["label"]
        .as_str()
        .unwrap()
        .to_string();
    let query = format!("series={}&range=24h", urlencoding::encode(&label));
    let nozzle: Value = history(&app, &id, &query).await.json().await.unwrap();
    assert_eq!(nozzle["points"][0]["value"], 210.0);
    assert_eq!(nozzle["points"][0]["target"], 215.0);

    let fan_label = printers[0]["details"]["fans"][0]["label"].as_str().unwrap();
    let query = format!(
        "series={}&range=24h",
        urlencoding::encode(&format!("fan:{fan_label}"))
    );
    let fan: Value = history(&app, &id, &query).await.json().await.unwrap();
    assert_eq!(fan["stats"]["now"], 80.0);
}

#[tokio::test]
async fn a_printer_without_a_session_or_a_query_without_a_range_is_refused() {
    let db = database().await;
    let app = common::serve(&db.pool).await;
    let unknown = uuid::Uuid::new_v4().to_string();
    let response = history(&app, &unknown, "series=bed&range=24h").await;
    assert_eq!(response.status(), reqwest::StatusCode::NOT_FOUND);
    let response = history(&app, &unknown, "series=bed").await;
    assert_eq!(response.status(), reqwest::StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn samples_outlast_a_restart_of_the_service_and_old_ones_are_deleted() {
    let db = database().await;
    let address = common::serve_fake(moonraker()).await;
    let first = common::serve(&db.pool).await;
    let id = add(&first, &address).await;
    until(async || samples(&db, &id).await > 0).await;

    // A sample from an hour ago, and one from before the retention period.
    let printer = uuid::Uuid::parse_str(&id).unwrap();
    sqlx::query(
        "insert into readings (printer_id, at, series, value) values
         ($1, now() - interval '1 hour', 'bed', 58.0),
         ($1, now() - interval '8 days', 'bed', 40.0)",
    )
    .bind(printer)
    .execute(&db.pool)
    .await
    .unwrap();

    // A restarted service on the same database starts a new session, whose first sample prunes.
    first.state.sessions.stop(printer);
    let second = common::serve(&db.pool).await;
    prism3d::resume(&db.pool, &reqwest::Client::new(), &second.state.sessions)
        .await
        .unwrap();
    until(async || {
        let old: i64 = sqlx::query_scalar(
            "select count(*) from readings where printer_id = $1 and value = 40.0",
        )
        .bind(printer)
        .fetch_one(&db.pool)
        .await
        .unwrap();
        old == 0
    })
    .await;
    let week: Value = history(&second, &id, "series=bed&range=7d")
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(
        week["points"][0]["value"], 58.0,
        "the hour-old sample is kept"
    );
    assert_eq!(week["stats"]["min"], 58.0);
    let six: Value = history(&second, &id, "series=bed&range=6h")
        .await
        .json()
        .await
        .unwrap();
    let span = six["to"].as_i64().unwrap() - six["from"].as_i64().unwrap();
    assert_eq!(span, 6 * 60 * 60);
}

#[tokio::test]
async fn removing_a_printer_deletes_its_samples() {
    let db = database().await;
    let address = common::serve_fake(moonraker()).await;
    let app = common::serve(&db.pool).await;
    let id = add(&app, &address).await;
    until(async || samples(&db, &id).await > 0).await;
    let removed = reqwest::Client::new()
        .delete(format!("{}/api/printers/{id}", app.url))
        .send()
        .await
        .unwrap();
    assert!(removed.status().is_success());
    assert_eq!(samples(&db, &id).await, 0);
}
