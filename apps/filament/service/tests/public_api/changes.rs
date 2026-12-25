//! The change stream (ADR 0020): a committed change is announced to an open stream, a rolled-back
//! one never is, and a listener that lost its connection tells every stream to read everything
//! again.

use crate::support;

use std::time::Duration;

use filament_service::Database;
use serde_json::Value;
use serde_json::json;
use support::BASIC_RED;
use support::Service;
use support::service;

/// An open `GET /api/filament/events`, read an event at a time.
struct Stream {
    response: reqwest::Response,
    buffered: String,
}

impl Stream {
    async fn open(service: &Service) -> Self {
        Self::from_response(service.fetch("/api/filament/events").await)
    }

    fn from_response(response: reqwest::Response) -> Self {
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

    /// The first whole event block read, taken from what is read.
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

    /// The next event of `kind` that names `id`, skipping any other.
    async fn naming(&mut self, kind: &str, id: &str) -> Value {
        loop {
            let data = self.next_of(kind).await;
            if ids(&data).contains(&id) {
                return data;
            }
        }
    }

    /// The next event of `kind`, skipping any other, such as the `reset` sent when the listener
    /// first connects.
    async fn next_of(&mut self, kind: &str) -> Value {
        loop {
            let (name, data) = self.next().await;
            if name == kind {
                return data;
            }
        }
    }

    /// Position reports invalidate all places. The worker may also create an
    /// AMS or holder, which announces just its code in a separate batch.
    async fn next_position_event(&mut self) -> String {
        loop {
            let (name, data) = self.next().await;
            if name == "places" && data.get("ids").is_none() {
                assert_eq!(data, json!({}));
                return name;
            }
            if name == "test-end" {
                return name;
            }
        }
    }

    /// Delivery can coalesce changes or send separate invalidations. The
    /// marker, not the number of invalidations, closes this report's window.
    async fn saw_position_change(&mut self, service: &Service) -> bool {
        Self::mark_end(service).await;
        let mut changed = false;
        while self.next_position_event().await == "places" {
            changed = true;
        }
        changed
    }

    // The stream groups notices by kind in sorted order. This marker follows
    // earlier place and spool notices even if the relay gathers them in one batch.
    async fn mark_end(service: &Service) {
        match &service.pool {
            Database::Postgres(pool) => {
                sqlx::query("select pg_notify('filament_changes', 'test-end:')")
                    .execute(pool)
                    .await
                    .expect("mark the end of the report");
            }
            Database::Sqlite(pool) => {
                sqlx::query("insert into filament_notices (notice) values ('test-end:')")
                    .execute(pool)
                    .await
                    .expect("mark the end of the report");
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

fn ids(data: &Value) -> Vec<&str> {
    data["ids"]
        .as_array()
        .expect("ids")
        .iter()
        .map(|id| id.as_str().expect("id"))
        .collect()
}

async fn add_spool(service: &Service) -> String {
    service
        .add(json!({
            "color_id": BASIC_RED,
            "starting_weight_grams": 1000,
            "bought_as": "refill",
        }))
        .await
}

async fn add_shelf(service: &Service, name: &str) -> String {
    let (status, body) = service
        .post(
            "/api/filament/places",
            json!({ "name": name, "kind": "shelf" }),
        )
        .await;
    assert_eq!(status, 201, "{body}");
    body["code"].as_str().expect("code").to_string()
}

#[tokio::test]
async fn climate_binding_notices_follow_committed_edits_without_binding_details() {
    const SOURCE: &str = "http://127.0.0.1:1";
    let source_id = uuid::Uuid::from_u128(1);
    let (service, member) = support::local::with_member().await;
    sqlx::query("insert into home_assistant_connection (url, source_id, access_token) values ($1, $2, 'fixture-only')")
        .bind(SOURCE)
        .bind(source_id)
        .execute(&service.host_pool)
        .await
        .expect("configure the fixture source");
    let shelf = add_shelf(&service, "Sensor shelf").await;
    let client = member.client(0);
    let mut stream = Stream::from_response(
        client
            .get(service.url("/api/filament/events"))
            .send()
            .await
            .expect("open inventory stream"),
    );
    Stream::mark_end(&service).await;
    stream.next_of("test-end").await;

    let path = format!("/api/filament/place-climate/{shelf}");
    let device = json!({
        "source": SOURCE, "source_id": source_id, "device_id": "fixture-sensor",
        "device_name": "Fixture hygrometer", "entities": { "humidity": "sensor.fixture_humidity" },
    });
    let (status, saved) = service
        .send(reqwest::Method::PUT, &path, Some(device))
        .await;
    assert_eq!(status, 200, "{saved}");
    assert_eq!(stream.next_of("places").await, json!({ "ids": [&shelf] }));
    let bindings = || async {
        client
            .get(service.url("/api/filament/place-climate"))
            .send()
            .await
            .unwrap()
            .json::<Value>()
            .await
            .unwrap()
    };
    let attached = bindings().await;
    assert_eq!(attached["bindings"][0]["place"], shelf);
    assert_eq!(attached["bindings"][0]["device_name"], "");
    assert_eq!(attached["bindings"][0]["source"], "");

    let stale = format!("{path}?revision={}", uuid::Uuid::nil());
    assert_eq!(
        service.send(reqwest::Method::DELETE, &stale, None).await.0,
        409
    );
    Stream::mark_end(&service).await;
    assert_eq!(stream.next().await.0, "test-end");
    assert_eq!(bindings().await, attached);

    let revision = saved["revision"].as_str().expect("binding revision");
    let current = format!("{path}?revision={revision}");
    assert_eq!(
        service
            .send(reqwest::Method::DELETE, &current, None)
            .await
            .0,
        204
    );
    assert_eq!(stream.next_of("places").await, json!({ "ids": [&shelf] }));
    assert_eq!(bindings().await, json!({ "bindings": [] }));
}

#[tokio::test]
async fn a_new_spool_is_announced_by_its_code() {
    let service = service().await;
    let mut stream = Stream::open(&service).await;

    let code = add_spool(&service).await;

    let data = stream.next_of("spools").await;
    assert_eq!(ids(&data), [code.as_str()]);
}

#[tokio::test]
async fn places_is_refreshed_when_a_report_changes_without_moving_a_spool() {
    let service = service().await;
    let printer = uuid::Uuid::new_v4();
    service.reads(printer, "ams:0", 1, None).await;
    service.catch_up_materials().await;
    service.get("/api/filament/places").await;
    let mut stream = Stream::open(&service).await;
    Stream::mark_end(&service).await;
    stream.next_of("test-end").await;
    service.reads(printer, "ams:0", 1, Some("AABB")).await;
    service.wake_materials();
    assert_eq!(stream.next_position_event().await, "places");
    for attached in [false, true] {
        sqlx::query("update printer_positions set attached = $1 where printer_id = $2")
            .bind(attached)
            .bind(printer)
            .execute(&service.machines_pool)
            .await
            .expect("change attachment");
        service.wake_materials();
        assert_eq!(stream.next_position_event().await, "places");
    }
}

#[tokio::test]
async fn a_change_rolled_back_is_never_announced() {
    let service = service().await;
    let mut stream = Stream::open(&service).await;
    let code = add_spool(&service).await;
    stream.next_of("spools").await;

    crate::owner_sql!(&service.pool, |pool| {
        let mut change = pool.begin().await.expect("begin");
        let updated = sqlx::query("update spools set seller = 'Store B' where code = $1")
            .bind(&code)
            .execute(&mut *change)
            .await
            .expect("update");
        assert_eq!(updated.rows_affected(), 1);
        change.rollback().await.expect("rollback");
    });
    Stream::mark_end(&service).await;
    assert_eq!(stream.next().await.0, "test-end");

    let shelf = add_shelf(&service, "Shelf A").await;
    assert_eq!(ids(&stream.next_of("places").await), [shelf.as_str()]);
}

#[tokio::test]
async fn a_shelf_removal_is_announced_only_when_its_commit_succeeds() {
    let service = support::standalone().await;
    let mut stream = Stream::open(&service).await;
    let places = |code: &str| ("places".to_string(), json!({"ids": [code]}));
    let shelf = add_shelf(&service, "Shelf A").await;
    let path = format!("/api/filament/places/{shelf}");
    assert_eq!(stream.next().await, places(&shelf));

    // Let the DELETE succeed, but refuse its COMMIT on this fixture only.
    crate::owner_sql!(
        &service.pool,
        sqlx::query(
            "create table held_shelf (
                code text references places(code) deferrable initially deferred
            )"
        ),
        execute
    )
    .unwrap();
    crate::owner_sql!(
        &service.pool,
        sqlx::query("insert into held_shelf values ($1)").bind(&shelf),
        execute
    )
    .unwrap();
    let (status, failure) = service.send(reqwest::Method::DELETE, &path, None).await;
    assert_eq!(status, 500, "{failure}");
    assert_eq!(service.get(&path).await["place"]["code"], shelf);

    // Another committed place closes the window, even if both codes were batched.
    let other = add_shelf(&service, "Shelf B").await;
    assert_eq!(stream.next().await, places(&other));

    crate::owner_sql!(
        &service.pool,
        sqlx::query("delete from held_shelf"),
        execute
    )
    .unwrap();
    assert_eq!(
        service.send(reqwest::Method::DELETE, &path, None).await.0,
        204
    );
    assert_eq!(stream.next().await, places(&shelf));
    assert_eq!(service.fetch(&path).await.status(), 404);
}

#[tokio::test]
async fn postgres_listener_loss_tells_every_stream_to_read_again() {
    let service = service().await;
    // Only Postgres uses LISTEN on a dedicated server connection.
    let Database::Postgres(pool) = &service.pool else {
        return;
    };
    let mut stream = Stream::open(&service).await;
    // The listener is up once a change reaches the stream.
    add_shelf(&service, "Shelf A").await;
    stream.next_of("places").await;

    let ended: Vec<bool> = sqlx::query_scalar(
        "select pg_terminate_backend(pid) from pg_stat_activity \
         where datname = current_database() \
         and query ilike 'listen%filament_changes%' and pid <> pg_backend_pid()",
    )
    .fetch_all(pool)
    .await
    .expect("terminate");
    assert_eq!(ended, [true]);

    assert_eq!(stream.next_of("reset").await, json!({}));
    // And it listens again.
    let shelf = add_shelf(&service, "Shelf B").await;
    assert_eq!(ids(&stream.next_of("places").await), [shelf.as_str()]);
}

#[tokio::test]
async fn a_drying_run_moved_to_another_dryer_is_announced_on_both() {
    let service = service().await;
    let mut stream = Stream::open(&service).await;
    let first = add_dryer(&service, "Dryer A").await;
    let second = add_dryer(&service, "Dryer B").await;
    let code = add_spool(&service).await;
    let (status, body) = service
        .post(
            "/api/filament/drying",
            json!({
                "place": first,
                "spools": [code],
                "temperature_celsius": 50,
                "hours": 8,
                "started_at": "2026-12-08T14:00:00Z",
            }),
        )
        .await;
    assert_eq!(status, 201, "{body}");
    // The run's own notices come after both dryers': wait for its spool, then its dryer.
    stream.naming("drying", &code).await;
    stream.naming("places", &first).await;

    crate::owner_sql!(
        &service.pool,
        sqlx::query("update drying_entries set place_id = (select id from places where code = $1)")
            .bind(&second),
        execute
    )
    .expect("move");

    // The event naming the new dryer names the old one too, so neither page keeps the old answer.
    let moved = stream.naming("places", &second).await;
    assert!(ids(&moved).contains(&first.as_str()), "{moved}");
}

async fn add_dryer(service: &Service, name: &str) -> String {
    let (status, body) = service
        .post(
            "/api/filament/places",
            json!({ "name": name, "kind": "dryer" }),
        )
        .await;
    assert_eq!(status, 201, "{body}");
    body["code"].as_str().expect("code").to_string()
}

#[tokio::test]
async fn an_update_that_changes_nothing_is_never_announced() {
    let service = service().await;
    let mut stream = Stream::open(&service).await;
    let first = add_shelf(&service, "Shelf A").await;
    stream.naming("places", &first).await;

    let updated = crate::owner_sql!(
        &service.pool,
        sqlx::query("update places set name = name where code = $1").bind(&first),
        execute
    )
    .expect("update");
    assert_eq!(updated, 1);
    Stream::mark_end(&service).await;
    assert_eq!(stream.next().await.0, "test-end");

    let second = add_shelf(&service, "Shelf B").await;
    assert_eq!(ids(&stream.next_of("places").await), [second.as_str()]);
}

#[tokio::test]
async fn a_spools_new_color_is_announced_to_the_spools_dried_with_it() {
    let service = service().await;
    let mut stream = Stream::open(&service).await;
    let dryer = add_dryer(&service, "Dryer A").await;
    let edited = add_spool(&service).await;
    let other = add_spool(&service).await;
    let (status, body) = service
        .post(
            "/api/filament/drying",
            json!({
                "place": dryer,
                "spools": [edited, other],
                "temperature_celsius": 50,
                "hours": 8,
                "started_at": "2026-12-08T14:00:00Z",
            }),
        )
        .await;
    assert_eq!(status, 201, "{body}");
    stream.naming("drying", &other).await;

    crate::owner_sql!(
        &service.pool,
        sqlx::query("update spools set details_edited = '{\"color\": \"Teal\"}' where code = $1")
            .bind(&edited),
        execute
    )
    .expect("color");

    // The other spool's run lists the edited spool's color, so its answer changed too.
    stream.naming("drying", &other).await;
}

#[tokio::test]
async fn a_position_note_that_appears_or_goes_with_its_unit_is_announced_and_a_repeat_is_not() {
    let service = service().await;
    let printer = uuid::Uuid::from_u128(1);
    sqlx::query("insert into printers (id, name, model) values ($1, 'H3C', 'H2C')")
        .bind(printer)
        .execute(&service.machines_pool)
        .await
        .expect("printer");
    service.catch_up_materials().await;
    let mut stream = Stream::open(&service).await;
    let write = |attached: bool| {
        let pool = service.machines_pool.clone();
        async move {
            sqlx::query(
                "insert into printer_positions (printer_id, holder, unit_id, unit_model, \
                 position, note, attached) values ($1, 'ams:32', 32, 'AMS 3H', 1, \
                 'may_be_on_external_holder', $2) on conflict (printer_id, holder, position) \
                 do update set attached = $2, seen_at = now() \
                 where printer_positions.attached is distinct from excluded.attached",
            )
            .bind(printer)
            .bind(attached)
            .execute(&pool)
            .await
            .expect("position");
        }
    };

    write(true).await;
    service.catch_up_materials().await;
    assert!(stream.saw_position_change(&service).await);
    // A repeat cannot hide in the unplug's batch or pass merely because the listener is slow.
    write(true).await;
    service.catch_up_materials().await;
    assert!(!stream.saw_position_change(&service).await);
    write(false).await;
    service.catch_up_materials().await;
    assert!(stream.saw_position_change(&service).await);
}
