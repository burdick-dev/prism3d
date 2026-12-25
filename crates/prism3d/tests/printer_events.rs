//! The workshop's change stream (ADR 0020): each changed printer is sent as the list shows it, a
//! removed one as removed, a new sample by its printer, and a listener that lost its connection
//! tells every stream to read everything again.

#[path = "common/mod.rs"]
mod anonymous;
use anonymous::equipment as common;

use std::time::Duration;

use axum::routing::get;
use common::database;
use common::sse::Stream;
use serde_json::Value;
use serde_json::json;
use uuid::Uuid;

/// A Moonraker standing by, with its nozzle and bed cold.
fn moonraker() -> axum::Router {
    axum::Router::new()
        .route(
            "/server/info",
            get(|| async { axum::Json(json!({"result": {"components": ["database"]}})) }),
        )
        .route(
            "/printer/objects/list",
            get(|| async {
                let objects = ["print_stats", "extruder", "heater_bed"];
                axum::Json(json!({"result": {"objects": objects}}))
            }),
        )
        .route(
            "/printer/objects/query",
            get(|| async {
                axum::Json(json!({"result": {"status": {
                    "print_stats": {"state": "standby", "filename": ""},
                    "extruder": {"temperature": 24.0, "target": 0.0},
                    "heater_bed": {"temperature": 23.0}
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
        .expect("add")
        .json()
        .await
        .expect("json");
    created["id"].as_str().expect("id").to_string()
}

fn names(id: &str) -> impl Fn(&Value) -> bool + '_ {
    move |data| data["id"] == id
}

#[tokio::test]
async fn requiring_sign_in_closes_a_quiet_guest_stream() {
    let (db, guest) = anonymous::serve_with_database().await;
    let mut stream = reqwest::get(format!("{}/api/printers/events", guest.url))
        .await
        .unwrap();
    assert_eq!(stream.status(), 200);
    assert!(stream.chunk().await.unwrap().is_some());
    sqlx::query("update sign_in_policy set required=true")
        .execute(&db.host_pool)
        .await
        .unwrap();
    tokio::time::pause();
    tokio::time::advance(Duration::from_secs(11)).await;
    tokio::time::resume();
    let next = tokio::time::timeout(Duration::from_secs(3), stream.chunk())
        .await
        .unwrap()
        .unwrap();
    assert!(next.is_none());
}

#[tokio::test]
async fn guest_snapshots_and_events_both_hide_connection_details() {
    let db = database().await;
    let admin = common::serve(&db).await;
    let guest = anonymous::serve(&db).await;
    let mut events = Stream::open(&guest).await;
    let address = common::serve_fake(moonraker()).await;
    let id = add(&admin, &address).await;
    let event = events.next_where("printer", names(&id)).await;
    let read = |app: &common::App| reqwest::get(format!("{}/api/printers", app.url));
    let privileged = read(&admin).await.unwrap();
    let public = read(&guest).await.unwrap();
    for response in [&privileged, &public] {
        assert_eq!(response.headers()["cache-control"], "private, no-store");
    }
    assert!(privileged.text().await.unwrap().contains(&address));
    let list: Value = public.json().await.unwrap();
    for printer in [&event, &list[0]] {
        assert_eq!(printer["name"], "Voron");
        assert_eq!(printer["address"], "");
        assert!(!printer.to_string().contains(&address)); // allow-text-assert: proves the printer's address is absent from what a guest is sent
    }
}

#[tokio::test]
async fn a_printer_added_is_sent_as_the_list_shows_it() {
    let db = database().await;
    let address = common::serve_fake(moonraker()).await;
    let app = common::serve(&db).await;
    let mut stream = Stream::open(&app).await;

    let id = add(&app, &address).await;

    let printer = stream.next_where("printer", names(&id)).await;
    assert_eq!(printer["name"], "Voron");
    assert_eq!(printer["address"], format!("http://{address}"));
}

const FIRST: Uuid = Uuid::from_u128(1);
const SECOND: Uuid = Uuid::from_u128(2);

/// Seed before serving, without resuming sessions: only API writes can change these cards.
async fn finished_printers(db: &common::Database) -> common::App {
    machines_sql!(
        &db.pool,
        sqlx::query(
            "insert into printers (id, name, address, status, job_state) values
             ($1, 'First', 'http://127.0.0.1:9', 'connected', 'complete'),
             ($2, 'Second', 'http://127.0.0.1:10', 'connected', 'complete')"
        )
        .bind(FIRST)
        .bind(SECOND),
        execute
    )
    .unwrap();
    common::serve(db).await
}

async fn clear_plate(app: &common::App, id: Uuid) {
    let response = common::client()
        .post(format!("{}/api/printers/{id}/plate-cleared", app.url))
        .json(&json!({"ended_at": null}))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 204);
}

async fn expect_cleared(stream: &mut Stream, id: Uuid) {
    let (kind, card) = stream.next_event().await;
    assert_eq!(kind, "printer");
    assert_eq!(card["id"], json!(id));
    assert_eq!(card["plate_cleared"], true);
}

async fn remove(app: &common::App, id: Uuid) -> reqwest::StatusCode {
    common::client()
        .delete(format!("{}/api/printers/{id}", app.url))
        .send()
        .await
        .unwrap()
        .status()
}

/// A leaked event could arrive on either side of the second printer's update in one batch.
/// Wait for that update before committing its removal, then check both events unfiltered.
async fn only_the_second_printer_changes(app: &common::App, stream: &mut Stream) {
    clear_plate(app, SECOND).await;
    expect_cleared(stream, SECOND).await;

    assert_eq!(remove(app, SECOND).await, 204);
    assert_eq!(
        stream.next_event().await,
        ("removed".into(), json!({"id": SECOND}))
    );
}

#[tokio::test]
async fn a_printer_removal_is_announced_only_when_its_commit_succeeds() {
    let db = database().await;
    let app = finished_printers(&db).await;
    let mut stream = Stream::open(&app).await;

    // A deferred reference rejects the commit after the printer has been deleted.
    machines_sql!(
        &db.pool,
        sqlx::query(
            "create table held_printer (
                id uuid references printers(id) deferrable initially deferred
            )"
        ),
        execute
    )
    .unwrap();
    machines_sql!(
        &db.pool,
        sqlx::query("insert into held_printer values ($1)").bind(FIRST),
        execute
    )
    .unwrap();
    assert_eq!(remove(&app, FIRST).await, 500);
    only_the_second_printer_changes(&app, &mut stream).await;

    let saved: Vec<Value> = reqwest::get(format!("{}/api/printers", app.url))
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0]["id"], json!(FIRST));

    machines_sql!(&db.pool, sqlx::query("delete from held_printer"), execute).unwrap();
    assert_eq!(remove(&app, FIRST).await, 204);
    assert_eq!(
        stream.next_event().await,
        ("removed".into(), json!({"id": FIRST}))
    );
}

#[tokio::test]
async fn clearing_an_already_clear_plate_does_not_resend_the_printer() {
    let db = database().await;
    let app = finished_printers(&db).await;
    let mut stream = Stream::open(&app).await;
    clear_plate(&app, FIRST).await;
    expect_cleared(&mut stream, FIRST).await;

    clear_plate(&app, FIRST).await;
    only_the_second_printer_changes(&app, &mut stream).await;
}

#[tokio::test]
async fn a_printer_wait_can_follow_a_change_after_the_snapshot() {
    let (db, app) = common::serve_with_database().await;
    let address = common::serve_fake(moonraker()).await;
    let id = add(&app, &address).await;
    let snapshot_seen = tokio::sync::Notify::new();

    let listed = common::listed_when(&app, Duration::from_secs(3), |printer| {
        if printer["name"] == "Voron" {
            snapshot_seen.notify_one();
        }
        printer["name"] == "Renamed"
    });
    let rename = async {
        snapshot_seen.notified().await;
        machines_sql!(
            &db.pool,
            sqlx::query("update printers set name = 'Renamed' where id = $1")
                .bind(uuid::Uuid::parse_str(&id).unwrap()),
            execute
        )
        .expect("rename");
    };
    let (printer, ()) = tokio::join!(listed, rename);
    assert_eq!(printer["id"], id);
}

// The card shows some fields for a minute only, such as how long a printer was gone once it
// answers again: the list works them out as it is read. A printer that answers is sent again on
// each poll, since each poll saves when it was seen, so those fields leave the card on time.
// Adding it is one event and its first poll, which fills its readings, another: only a later poll
// can send it again with those readings.
#[tokio::test]
async fn a_printer_that_answers_is_sent_again_on_each_poll() {
    let db = database().await;
    let address = common::serve_fake(moonraker()).await;
    let app = common::serve(&db).await;
    let mut stream = Stream::open(&app).await;
    let id = add(&app, &address).await;
    let polled = |data: &Value| data["id"] == id && data["nozzle_temp"] == 24.0;

    stream.next_where("printer", polled).await;
    let later = stream.next_where("printer", polled).await;

    assert_eq!(later["name"], "Voron");
}

#[tokio::test]
async fn a_moonraker_session_has_no_recovery_actions_and_is_gone_after_the_removed_event() {
    let (_db, app) = common::serve_with_database().await;
    let address = common::serve_fake(moonraker()).await;
    let mut stream = Stream::open(&app).await;
    let id = add(&app, &address).await;
    stream.next_where("printer", names(&id)).await;

    let printer = format!("{}/api/printers/{id}", app.url);
    let recovery = format!("{printer}/recovery");
    let client = reqwest::Client::new();
    let read = client
        .get(&recovery)
        .query(&[("refresh", true)])
        .send()
        .await
        .unwrap();
    assert_eq!(read.status(), 200);
    assert_eq!(
        read.json::<Value>().await.unwrap(),
        json!({"state": "unavailable"})
    );
    let attempt = client
        .post(&recovery)
        .json(&json!({"offer": uuid::Uuid::new_v4(), "action": "refill_resume"}))
        .send()
        .await
        .unwrap();
    assert_eq!(attempt.status(), 409);
    assert_eq!(
        attempt.json::<Value>().await.unwrap(),
        json!({"error": "recovery_changed"})
    );

    let removed = client.delete(printer).send().await.unwrap();
    assert!(removed.status().is_success());
    stream.next_where("removed", names(&id)).await;
    assert_eq!(client.get(recovery).send().await.unwrap().status(), 404);
}

#[tokio::test]
async fn a_new_sample_is_announced_by_its_printer() {
    let db = database().await;
    let address = common::serve_fake(moonraker()).await;
    let app = common::serve(&db).await;
    let mut stream = Stream::open(&app).await;
    let id = add(&app, &address).await;

    let at = chrono::Utc::now() + chrono::TimeDelta::hours(1);
    machines_sql!(
        &db.pool,
        |timestamp| sqlx::query(
            "insert into readings (printer_id, at, series, value)
             values ($1, $2, 'bed', 23), ($1, $2, 'nozzle', 24)",
        )
        .bind(uuid::Uuid::parse_str(&id).unwrap())
        .bind(timestamp(at)),
        execute
    )
    .expect("sample");

    stream
        .next_where("sampled", |data| data["ids"] == json!([id]))
        .await;
}

#[tokio::test]
async fn a_printers_cleared_history_is_announced_as_a_sample() {
    let db = database().await;
    let app = common::serve(&db).await;
    // A printer with no session, so nothing but this test adds or clears its readings.
    let id = uuid::Uuid::new_v4();
    machines_sql!(
        &db.pool,
        sqlx::query(
            "insert into printers (id, name, protocol, address, status)
             values ($1, 'Voron', 'moonraker', 'http://127.0.0.1:9', 'unavailable')",
        )
        .bind(id),
        execute
    )
    .expect("printer");
    let mut stream = Stream::open(&app).await;
    let at = chrono::Utc::now() + chrono::TimeDelta::hours(1);
    machines_sql!(
        &db.pool,
        |timestamp| sqlx::query(
            "insert into readings (printer_id, at, series, value) values ($1, $2, 'bed', 23)",
        )
        .bind(id)
        .bind(timestamp(at)),
        execute
    )
    .expect("sample");
    stream
        .next_where("sampled", |data| data["ids"] == json!([id]))
        .await;

    // An edit that points the printer at another machine clears what the last one read.
    machines_sql!(
        &db.pool,
        sqlx::query("delete from readings where printer_id = $1").bind(id),
        execute
    )
    .expect("clear");

    stream
        .next_where("sampled", |data| data["ids"] == json!([id]))
        .await;
}

#[tokio::test]
async fn a_change_source_that_becomes_unavailable_tells_every_stream_to_read_again() {
    let db = database().await;
    let app = common::serve(&db).await;
    let mut stream = Stream::open(&app).await;

    match &db.pool {
        printer_service::database::Pool::Postgres(pool) => {
            let ended: i64 = sqlx::query_scalar(
                "select count(pg_terminate_backend(pid)) from pg_stat_activity \
                 where datname = current_database() \
                 and query ilike 'listen%printer_changes%' and pid <> pg_backend_pid()",
            )
            .fetch_one(pool)
            .await
            .expect("terminate");
            assert_eq!(ended, 1);
        }
        printer_service::database::Pool::Sqlite(pool) => {
            sqlx::query("alter table printer_change_outbox rename to unavailable_outbox")
                .execute(pool)
                .await
                .unwrap();
        }
    }

    stream.next_where("reset", |_| true).await;
    if let Some(pool) = db.pool.sqlite() {
        sqlx::query("alter table unavailable_outbox rename to printer_change_outbox")
            .execute(pool)
            .await
            .unwrap();
        // Re-baseline before the next insert; recovery is also announced as a reset.
        stream.next_where("reset", |_| true).await;
        let address = common::serve_fake(moonraker()).await;
        let id = add(&app, &address).await;
        assert_eq!(
            stream.next_where("printer", names(&id)).await["name"],
            "Voron"
        );
    }
}
