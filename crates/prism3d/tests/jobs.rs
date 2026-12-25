//! A print a desktop slicer started, recorded as a job with its events (#7), against a fake
//! Moonraker whose print the test moves along.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::Mutex;
use std::time::Duration;

use axum::extract::Query;
use axum::response::IntoResponse;
use axum::routing::get;
use common::App;
use common::Database;
use prism3d::Sessions;
use serde_json::Value;
use serde_json::json;
use uuid::Uuid;

#[path = "common/mod.rs"]
mod anonymous;
use anonymous::equipment as common;

#[path = "jobs/recording.rs"]
mod recording;

/// What the fake printer is doing: its print state, file, and history job id. `None` for the
/// state means it does not answer.
#[derive(Clone, Default)]
struct Print {
    state: Option<&'static str>,
    file: &'static str,
    job_id: Option<&'static str>,
    /// The history has not listed this print yet: its newest entry is still this earlier one.
    lag: Option<&'static str>,
    /// Klipper's message, which it sets when a print ends on an error.
    message: &'static str,
    filament_used: Value,
}

type Printer = Arc<Mutex<Print>>;

fn set(
    printer: &Printer,
    state: Option<&'static str>,
    file: &'static str,
    job_id: Option<&'static str>,
) {
    *printer.lock().unwrap() = Print {
        state,
        file,
        job_id,
        ..Print::default()
    };
}

async fn fake_moonraker(printer: Printer) -> String {
    // One session polls this printer. Keep history on the same report as
    // print_stats even if the test advances the printer between requests.
    let history = Arc::new(Mutex::new(Print::default()));
    let snapshot = history.clone();
    let router = axum::Router::new()
        .route(
            "/server/info",
            get(|| async {
                axum::Json(json!({"result": {"klippy_state": "ready", "components": []}}))
            }),
        )
        .route(
            "/printer/objects/query",
            get(move |Query(objects): Query<HashMap<String, String>>| async move {
                let print = printer.lock().unwrap().clone();
                if objects.contains_key("print_stats") {
                    *snapshot.lock().unwrap() = print.clone();
                }
                let Some(state) = print.state else {
                    return axum::http::StatusCode::SERVICE_UNAVAILABLE.into_response();
                };
                axum::Json(json!({"result": {"status": {
                    "print_stats": {"state": state, "filename": print.file, "print_duration": 60.0,
                                    "filament_used":print.filament_used,"message": print.message},
                    "virtual_sdcard": {"progress": 0.5}
                }}}))
                .into_response()
            }),
        )
        .route(
            "/server/history/list",
            get(move || async move {
                let print = history.lock().unwrap().clone();
                let running = matches!(print.state, Some("printing" | "paused"));
                let newest = match (print.lag, print.job_id) {
                    (Some(earlier), _) => Some((earlier, "completed")),
                    (None, Some(id)) => Some((id, if running { "in_progress" } else { "completed" })),
                    (None, None) => None,
                };
                let jobs: Vec<Value> = newest
                    .map(|(id, status)| json!({"job_id": id, "filename": print.file, "status": status}))
                    .into_iter()
                    .collect();
                axum::Json(json!({"result": {"count": jobs.len(), "jobs": jobs}}))
            }),
        );
    common::serve_fake(router).await
}

struct Bench {
    app: App,
    printer: Printer,
    id: Uuid,
}

async fn bench(db: &Database, print: Print) -> Bench {
    let printer: Printer = Arc::new(Mutex::new(print));
    let address = fake_moonraker(printer.clone()).await;
    let app = common::serve(db).await;
    let created: Value = common::client()
        .post(format!("{}/api/printers", app.url))
        .json(&json!({ "name": "Bench U1", "address": address, "model": "snapmaker-u1" }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let id = created["id"].as_str().unwrap().parse().unwrap();
    Bench { app, printer, id }
}

/// Each job of the printer, oldest first: its name, the printer's id for it, whether it ended,
/// and its events in order.
async fn jobs(
    db: &Database,
    printer: Uuid,
) -> Vec<(Option<String>, Option<String>, bool, Vec<String>)> {
    let rows: Vec<(Uuid, Option<String>, Option<String>, bool)> = machines_sql!(
        &db.pool,
        sqlx::query_as(
            "select id, name, printer_job_id, ended_at is not null from jobs
             where printer_id = $1 order by started_at, created_at",
        )
        .bind(printer),
        fetch_all
    )
    .unwrap();
    let mut out = Vec::new();
    for (id, name, printer_job_id, ended) in rows {
        let events: Vec<String> = machines_sql!(
            &db.pool,
            sqlx::query_scalar(
                "select kind from job_events where job_id = $1 order by occurred_at, created_at",
            )
            .bind(id),
            fetch_all
        )
        .unwrap();
        out.push((name, printer_job_id, ended, events));
    }
    out
}

/// Waits, a poll at a time, until the printer's jobs are `want`.
async fn until_jobs(db: &Database, printer: Uuid, want: &[(&str, Option<&str>, bool, &[&str])]) {
    let want: Vec<_> = want
        .iter()
        .map(|(name, id, ended, events)| {
            (
                Some((*name).to_string()),
                id.map(str::to_string),
                *ended,
                events
                    .iter()
                    .map(|kind| (*kind).to_string())
                    .collect::<Vec<_>>(),
            )
        })
        .collect();
    let mut seen = Vec::new();
    for _ in 0..200 {
        seen = jobs(db, printer).await;
        if seen == want {
            return;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("jobs were {seen:?}, not {want:?}");
}

const PRINTING: Option<&str> = Some("printing");

#[tokio::test]
async fn a_print_is_recorded_from_start_through_pause_and_resume_to_its_finish() {
    let db = common::database().await;
    let print = Print {
        state: PRINTING,
        file: "bracket.gcode",
        job_id: Some("0000A1"),
        ..Print::default()
    };
    let Bench { printer, id, .. } = bench(&db, print).await;
    until_jobs(
        &db,
        id,
        &[("bracket.gcode", Some("0000A1"), false, &["started"])],
    )
    .await;

    set(&printer, Some("paused"), "bracket.gcode", Some("0000A1"));
    until_jobs(
        &db,
        id,
        &[(
            "bracket.gcode",
            Some("0000A1"),
            false,
            &["started", "paused"],
        )],
    )
    .await;

    set(&printer, PRINTING, "bracket.gcode", Some("0000A1"));
    let resumed: &[&str] = &["started", "paused", "resumed"];
    until_jobs(
        &db,
        id,
        &[("bracket.gcode", Some("0000A1"), false, resumed)],
    )
    .await;

    set(&printer, Some("complete"), "bracket.gcode", Some("0000A1"));
    let finished: &[&str] = &["started", "paused", "resumed", "finished"];
    until_jobs(
        &db,
        id,
        &[("bracket.gcode", Some("0000A1"), true, finished)],
    )
    .await;
}

#[tokio::test]
async fn a_stopped_print_and_a_failed_one_end_differently() {
    let db = common::database().await;
    let print = Print {
        state: PRINTING,
        file: "bracket.gcode",
        job_id: Some("1"),
        ..Print::default()
    };
    let Bench { printer, id, .. } = bench(&db, print).await;
    until_jobs(
        &db,
        id,
        &[("bracket.gcode", Some("1"), false, &["started"])],
    )
    .await;
    set(&printer, Some("cancelled"), "bracket.gcode", Some("1"));
    until_jobs(
        &db,
        id,
        &[("bracket.gcode", Some("1"), true, &["started", "stopped"])],
    )
    .await;

    set(&printer, PRINTING, "lid.gcode", Some("2"));
    until_jobs(
        &db,
        id,
        &[
            ("bracket.gcode", Some("1"), true, &["started", "stopped"]),
            ("lid.gcode", Some("2"), false, &["started"]),
        ],
    )
    .await;
    set(&printer, Some("error"), "lid.gcode", Some("2"));
    until_jobs(
        &db,
        id,
        &[
            ("bracket.gcode", Some("1"), true, &["started", "stopped"]),
            (
                "lid.gcode",
                Some("2"),
                true,
                &["started", "error", "failed"],
            ),
        ],
    )
    .await;
}

#[tokio::test]
async fn a_print_klipper_ends_on_an_error_records_it_in_klippers_words_and_shows_it_as_stop() {
    let db = common::database().await;
    let print = Print {
        state: PRINTING,
        file: "lid.gcode",
        job_id: Some("3"),
        ..Print::default()
    };
    let Bench { printer, id, app } = bench(&db, print).await;
    until_jobs(&db, id, &[("lid.gcode", Some("3"), false, &["started"])]).await;
    *printer.lock().unwrap() = Print {
        state: Some("error"),
        file: "lid.gcode",
        job_id: Some("3"),
        message: "Heater extruder not heating at expected rate",
        ..Print::default()
    };
    until_jobs(
        &db,
        id,
        &[(
            "lid.gcode",
            Some("3"),
            true,
            &["started", "error", "failed"],
        )],
    )
    .await;
    let recorded: (String, String, Option<String>, Option<String>) = machines_sql!(
        &db.pool,
        sqlx::query_as("select message, level, code, said from job_events where kind = 'error'"),
        fetch_one
    )
    .unwrap();
    assert_eq!(
        recorded,
        (
            "printer.failed".to_string(),
            "stop".to_string(),
            None,
            Some("Heater extruder not heating at expected rate".to_string())
        )
    );
    let shown = until_list(&app, |printers| printers[0]["errors"][0].is_object()).await;
    assert_eq!(shown[0]["errors"][0]["level"], "stop");
    assert_eq!(shown[0]["errors"][0]["title"], "Print failed");
}

#[tokio::test]
async fn a_printer_that_stops_answering_mid_print_keeps_its_one_job() {
    let db = common::database().await;
    let print = Print {
        state: PRINTING,
        file: "bracket.gcode",
        job_id: None,
        ..Print::default()
    };
    let Bench { printer, id, app } = bench(&db, print).await;
    until_jobs(&db, id, &[("bracket.gcode", None, false, &["started"])]).await;

    set(&printer, None, "bracket.gcode", None);
    let gone = |printers: &Value| printers[0]["status"] == "unavailable";
    until_list(&app, gone).await;
    set(&printer, PRINTING, "bracket.gcode", None);
    until_list(&app, |printers| printers[0]["status"] == "connected").await;

    set(&printer, Some("complete"), "bracket.gcode", None);
    until_jobs(
        &db,
        id,
        &[("bracket.gcode", None, true, &["started", "finished"])],
    )
    .await;
}

#[tokio::test]
async fn a_restarted_service_carries_on_with_the_job_it_left_open() {
    let db = common::database().await;
    let print = Print {
        state: PRINTING,
        file: "bracket.gcode",
        job_id: Some("7"),
        ..Print::default()
    };
    let Bench { printer, id, app } = bench(&db, print).await;
    until_jobs(
        &db,
        id,
        &[("bracket.gcode", Some("7"), false, &["started"])],
    )
    .await;
    app.state.printer.sessions().stop(id);

    let restarted = Sessions::new(Duration::from_millis(50));
    prism3d::resume(&db.pool, &reqwest::Client::new(), &restarted)
        .await
        .unwrap();
    set(&printer, Some("complete"), "bracket.gcode", Some("7"));
    until_jobs(
        &db,
        id,
        &[("bracket.gcode", Some("7"), true, &["started", "finished"])],
    )
    .await;
    restarted.stop(id);
}

#[tokio::test]
async fn removing_a_printer_keeps_its_jobs_with_its_name() {
    let db = common::database().await;
    let print = Print {
        state: PRINTING,
        file: "bracket.gcode",
        job_id: Some("9"),
        ..Print::default()
    };
    let Bench { id, app, .. } = bench(&db, print).await;
    until_jobs(
        &db,
        id,
        &[("bracket.gcode", Some("9"), false, &["started"])],
    )
    .await;

    let removed = common::client()
        .delete(format!("{}/api/printers/{id}", app.url))
        .send()
        .await
        .unwrap();
    assert_eq!(removed.status(), 204);
    let kept: Vec<(Option<Uuid>, Option<String>, bool)> = machines_sql!(
        &db.pool,
        sqlx::query_as("select printer_id, printer_name, ended_at is not null from jobs"),
        fetch_all
    )
    .unwrap();
    assert_eq!(kept, vec![(None, Some("Bench U1".to_string()), true)]);
}

/// Waits until the printer list passes `check`.
async fn until_list(app: &App, check: impl Fn(&Value) -> bool) -> Value {
    for _ in 0..200 {
        let printers: Value = common::client()
            .get(format!("{}/api/printers", app.url))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        if check(&printers) {
            return printers;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("the printer list never changed");
}

#[tokio::test]
async fn a_reprint_of_the_same_file_is_a_new_job_even_before_the_history_lists_it() {
    let db = common::database().await;
    let print = Print {
        state: PRINTING,
        file: "bracket.gcode",
        job_id: Some("1"),
        ..Print::default()
    };
    let Bench { printer, id, .. } = bench(&db, print).await;
    until_jobs(
        &db,
        id,
        &[("bracket.gcode", Some("1"), false, &["started"])],
    )
    .await;
    set(&printer, Some("complete"), "bracket.gcode", Some("1"));
    let first = (
        "bracket.gcode",
        Some("1"),
        true,
        &["started", "finished"][..],
    );
    until_jobs(&db, id, &[first]).await;

    // The reprint runs while the history still lists the first print as the newest job.
    *printer.lock().unwrap() = Print {
        state: PRINTING,
        file: "bracket.gcode",
        job_id: Some("2"),
        lag: Some("1"),
        ..Print::default()
    };
    until_jobs(
        &db,
        id,
        &[first, ("bracket.gcode", None, false, &["started"])],
    )
    .await;
    set(&printer, PRINTING, "bracket.gcode", Some("2"));
    until_jobs(
        &db,
        id,
        &[first, ("bracket.gcode", Some("2"), false, &["started"])],
    )
    .await;
}

#[tokio::test]
async fn a_print_first_seen_paused_is_recorded_as_paused() {
    let db = common::database().await;
    let print = Print {
        state: Some("paused"),
        file: "bracket.gcode",
        job_id: Some("3"),
        ..Print::default()
    };
    let Bench { printer, id, .. } = bench(&db, print).await;
    until_jobs(
        &db,
        id,
        &[("bracket.gcode", Some("3"), false, &["started", "paused"])],
    )
    .await;
    set(&printer, PRINTING, "bracket.gcode", Some("3"));
    let resumed: &[&str] = &["started", "paused", "resumed"];
    until_jobs(&db, id, &[("bracket.gcode", Some("3"), false, resumed)]).await;
}

#[tokio::test]
async fn a_reprint_that_starts_between_two_polls_is_still_a_new_job() {
    let db = common::database().await;
    let print = Print {
        state: PRINTING,
        file: "bracket.gcode",
        job_id: Some("4"),
        ..Print::default()
    };
    let Bench { printer, id, .. } = bench(&db, print).await;
    until_jobs(
        &db,
        id,
        &[("bracket.gcode", Some("4"), false, &["started"])],
    )
    .await;

    // The first print ended and the next began between polls: no poll saw it end.
    set(&printer, PRINTING, "bracket.gcode", Some("5"));
    until_jobs(
        &db,
        id,
        &[
            ("bracket.gcode", Some("4"), true, &["started"]),
            ("bracket.gcode", Some("5"), false, &["started"]),
        ],
    )
    .await;
}
