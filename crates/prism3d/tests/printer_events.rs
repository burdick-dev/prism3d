//! The workshop's change stream (ADR 0020): each changed printer is sent as the list shows it, a
//! removed one as removed, a new sample by its printer, and a listener that lost its connection
//! tells every stream to read everything again.

mod common;

use std::time::Duration;

use axum::routing::get;
use common::database;
use serde_json::Value;
use serde_json::json;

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

/// An open `GET /api/printers/events`, read an event at a time.
struct Stream {
    response: reqwest::Response,
    buffered: String,
}

impl Stream {
    async fn open(app: &common::App) -> Self {
        let response = reqwest::get(format!("{}/api/printers/events", app.url))
            .await
            .expect("stream");
        assert_eq!(response.status(), 200);
        assert_eq!(
            response.headers()["content-type"].to_str().expect("type"),
            "text/event-stream"
        );
        Self {
            response,
            buffered: String::new(),
        }
    }

    /// The next event's name and data, skipping comments.
    async fn next(&mut self) -> (String, Value) {
        loop {
            let Some(block) = self.take_block() else {
                self.read_more().await;
                continue;
            };
            if let Some(event) = parsed(&block) {
                return event;
            }
        }
    }

    fn take_block(&mut self) -> Option<String> {
        let end = self.buffered.find("\n\n")?;
        Some(self.buffered.drain(..end + 2).collect())
    }

    async fn read_more(&mut self) {
        let chunk = tokio::time::timeout(Duration::from_secs(10), self.response.chunk())
            .await
            .expect("an event within 10 seconds")
            .expect("chunk")
            .expect("the stream stays open");
        self.buffered
            .push_str(std::str::from_utf8(&chunk).expect("text"));
    }

    /// The next event of `kind` whose data `matches`, skipping any other, within 10 seconds: a
    /// polled printer's events keep coming, so waiting for one event alone would never end.
    async fn next_where(&mut self, kind: &str, matches: impl Fn(&Value) -> bool) -> Value {
        tokio::time::timeout(Duration::from_secs(10), self.find(kind, matches))
            .await
            .unwrap_or_else(|_| panic!("a {kind} event within 10 seconds"))
    }

    async fn find(&mut self, kind: &str, matches: impl Fn(&Value) -> bool) -> Value {
        loop {
            let (name, data) = self.next().await;
            if name == kind && matches(&data) {
                return data;
            }
        }
    }
}

/// An event block's name and data; `None` for a comment.
fn parsed(block: &str) -> Option<(String, Value)> {
    let mut name = None;
    let mut data = None;
    for line in block.lines() {
        if let Some(value) = line.strip_prefix("event: ") {
            name = Some(value.to_string());
        } else if let Some(value) = line.strip_prefix("data: ") {
            data = Some(serde_json::from_str(value).expect("json"));
        }
    }
    Some((name?, data?))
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
async fn a_printer_added_is_sent_as_the_list_shows_it() {
    let db = database().await;
    let address = common::serve_fake(moonraker()).await;
    let app = common::serve(&db.pool).await;
    let mut stream = Stream::open(&app).await;

    let id = add(&app, &address).await;

    let printer = stream.next_where("printer", names(&id)).await;
    assert_eq!(printer["name"], "Voron");
    assert_eq!(printer["address"], format!("http://{address}"));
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
    let app = common::serve(&db.pool).await;
    let mut stream = Stream::open(&app).await;
    let id = add(&app, &address).await;
    let polled = |data: &Value| data["id"] == id && data["nozzle_temp"] == 24.0;

    stream.next_where("printer", polled).await;
    let later = stream.next_where("printer", polled).await;

    assert_eq!(later["name"], "Voron");
}

#[tokio::test]
async fn a_printer_removed_is_sent_as_removed() {
    let db = database().await;
    let address = common::serve_fake(moonraker()).await;
    let app = common::serve(&db.pool).await;
    let mut stream = Stream::open(&app).await;
    let id = add(&app, &address).await;
    stream.next_where("printer", names(&id)).await;

    let removed = reqwest::Client::new()
        .delete(format!("{}/api/printers/{id}", app.url))
        .send()
        .await
        .expect("remove");
    assert!(removed.status().is_success(), "{}", removed.status());

    stream.next_where("removed", names(&id)).await;
}

#[tokio::test]
async fn a_new_sample_is_announced_by_its_printer() {
    let db = database().await;
    let address = common::serve_fake(moonraker()).await;
    let app = common::serve(&db.pool).await;
    let mut stream = Stream::open(&app).await;
    let id = add(&app, &address).await;

    sqlx::query(
        "insert into readings (printer_id, at, series, value) \
         values ($1::uuid, now() + interval '1 hour', 'bed', 23), \
                ($1::uuid, now() + interval '1 hour', 'nozzle', 24)",
    )
    .bind(&id)
    .execute(&db.pool)
    .await
    .expect("sample");

    stream
        .next_where("sampled", |data| data["ids"] == json!([id]))
        .await;
}

#[tokio::test]
async fn a_printers_cleared_history_is_announced_as_a_sample() {
    let db = database().await;
    let app = common::serve(&db.pool).await;
    // A printer with no session, so nothing but this test adds or clears its readings.
    let id = uuid::Uuid::new_v4().to_string();
    sqlx::query(
        "insert into printers (id, name, protocol, address, status) \
         values ($1::uuid, 'Voron', 'moonraker', 'http://127.0.0.1:9', 'unavailable')",
    )
    .bind(&id)
    .execute(&db.pool)
    .await
    .expect("printer");
    let mut stream = Stream::open(&app).await;
    sqlx::query(
        "insert into readings (printer_id, at, series, value) \
         values ($1::uuid, now() + interval '1 hour', 'bed', 23)",
    )
    .bind(&id)
    .execute(&db.pool)
    .await
    .expect("sample");
    stream
        .next_where("sampled", |data| data["ids"] == json!([id]))
        .await;

    // An edit that points the printer at another machine clears what the last one read.
    sqlx::query("delete from readings where printer_id = $1::uuid")
        .bind(&id)
        .execute(&db.pool)
        .await
        .expect("clear");

    stream
        .next_where("sampled", |data| data["ids"] == json!([id]))
        .await;
}

#[tokio::test]
async fn a_listener_that_lost_its_connection_tells_every_stream_to_read_again() {
    let db = database().await;
    let app = common::serve(&db.pool).await;
    let mut stream = Stream::open(&app).await;

    let ended: i64 = sqlx::query_scalar(
        "select count(pg_terminate_backend(pid)) from pg_stat_activity \
         where datname = current_database() \
         and query ilike 'listen%printer_changes%' and pid <> pg_backend_pid()",
    )
    .fetch_one(&db.pool)
    .await
    .expect("terminate");
    assert_eq!(ended, 1);

    stream.next_where("reset", |_| true).await;
}
