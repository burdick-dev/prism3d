//! The grams a print used (#12): what the printer service records a job used at each AMS position
//! comes off the spool there, and the job is listed in that spool's Recent prints. The printer
//! service writes `jobs`, `job_events` and `job_usage`; these tests write its rows directly.

// Print usage needs only part of the shared service helper.
#[allow(dead_code)]
mod support;

use std::time::Duration;

use serde_json::Value;
use serde_json::json;
use sqlx::PgPool;
use sqlx::postgres::PgListener;
use support::BASIC_RED;
use support::Service;
use uuid::Uuid;

const H2D: Uuid = Uuid::from_u128(1);
const SERIAL: &str = "19C06A510600123";
const TAG: &str = "A1B2C3D4E5F60718293A4B5C6D7E8F90";

/// The H2D with one AMS of four loaded positions, seen an hour ago, as the printer service writes
/// them.
async fn workshop(pool: &PgPool) {
    sqlx::query("insert into printers (id, name, model) values ($1, 'H2D Workshop', 'H2D')")
        .bind(H2D)
        .execute(pool)
        .await
        .expect("printer");
    sqlx::query(
        "insert into printer_positions (printer_id, holder, unit_id, unit_serial, unit_model, \
         position, loaded, material, seen_at) \
         select $1, 'ams:0', 0, $2, 'AMS 2 Pro', n, true, 'PLA', now() - interval '1 hour' \
         from generate_series(1, 4) n",
    )
    .bind(H2D)
    .bind(SERIAL)
    .execute(pool)
    .await
    .expect("positions");
}

async fn service() -> (Service, Value) {
    let service = support::service().await;
    workshop(&service.pool).await;
    let ams = ams(&service).await;
    (service, ams)
}

async fn ams(service: &Service) -> Value {
    let places = service.get("/api/filament/places").await;
    places["places"]
        .as_array()
        .expect("places")
        .iter()
        .find(|place| place["name"] == "H2D Workshop A")
        .expect("the AMS")["id"]
        .clone()
}

/// A 1000 g spool of Basic Red with 800 g left in AMS position `position`, with the RFID tag `tag`.
async fn spool(service: &Service, ams: &Value, position: i32, tag: Option<&str>) -> i64 {
    service
        .add(json!({
            "color_id": BASIC_RED,
            "starting_weight_grams": 1000,
            "remaining_weight_grams": 800,
            "bought_as": "refill",
            "place_id": ams,
            "position": position,
            "rfid_tag": tag.map(|value| json!({ "kind": "bambu_rfid", "value": value })),
        }))
        .await
}

/// Starts a job on the H2D, as the printer service opens one.
async fn job(pool: &PgPool, name: &str) -> Uuid {
    let id = Uuid::new_v4();
    sqlx::query(
        "insert into jobs (id, printer_id, name, printer_name) values ($1, $2, $3, 'H2D Workshop')",
    )
    .bind(id)
    .bind(H2D)
    .bind(name)
    .execute(pool)
    .await
    .expect("job");
    id
}

/// What the job used at AMS position `position`, as the printer service records it.
struct Used {
    position: i32,
    tag: Option<&'static str>,
    percents: Option<(f64, f64)>,
    slicer_grams: Option<f64>,
    progress: f64,
}

async fn used(pool: &PgPool, job: Uuid, used: Used) {
    sqlx::query(
        "insert into job_usage (job_id, printer_id, holder, unit_id, unit_serial, position, \
         tag_kind, tag, percent_at_start, percent_now, fed, slicer_grams, progress) \
         values ($1, $2, 'ams:0', 0, $3, $4, case when $5::text is null then null \
         else 'bambu_rfid' end, $5, $6, $7, true, $8, $9) \
         on conflict (job_id, holder, position) do update set percent_now = excluded.percent_now, \
         slicer_grams = excluded.slicer_grams, progress = excluded.progress",
    )
    .bind(job)
    .bind(H2D)
    .bind(SERIAL)
    .bind(used.position)
    .bind(used.tag)
    .bind(used.percents.map(|p| p.0))
    .bind(used.percents.map(|p| p.1))
    .bind(used.slicer_grams)
    .bind(used.progress)
    .execute(pool)
    .await
    .expect("usage");
}

/// Ends the job as the printer service does: `finished`, `stopped` or `failed`.
async fn end(pool: &PgPool, job: Uuid, kind: &str) {
    sqlx::query(
        "insert into job_events (id, job_id, kind, occurred_at) values ($1, $2, $3, now())",
    )
    .bind(Uuid::new_v4())
    .bind(job)
    .bind(kind)
    .execute(pool)
    .await
    .expect("end");
    sqlx::query("update jobs set ended_at = now() where id = $1")
        .bind(job)
        .execute(pool)
        .await
        .expect("ended");
}

async fn one(service: &Service, number: i64) -> Value {
    service.get(&format!("/api/filament/spools/{number}")).await
}

/// The spool's Recent prints as (name, state, grams), and what is left of it.
async fn prints(service: &Service, number: i64) -> (Vec<(String, String, Value)>, f64) {
    let spool = one(service, number).await;
    let prints = spool["prints"]
        .as_array()
        .expect("prints")
        .iter()
        .map(|print| {
            (
                print["name"].as_str().expect("name").to_string(),
                print["state"].as_str().expect("state").to_string(),
                print["grams"].clone(),
            )
        })
        .collect();
    (prints, spool["remaining_grams"].as_f64().expect("left"))
}

fn print(name: &str, state: &str, grams: Value) -> (String, String, Value) {
    (name.to_string(), state.to_string(), grams)
}

#[tokio::test]
async fn a_tagged_spool_loses_the_drop_in_its_percent_as_the_job_runs_and_however_it_ends() {
    let (service, ams) = service().await;
    let tagged = spool(&service, &ams, 1, Some(TAG)).await;
    let idle = spool(&service, &ams, 2, None).await;
    let pool = &service.pool;
    let bracket = job(pool, "Bracket").await;
    let percents = |now| Used {
        position: 1,
        tag: Some(TAG),
        percents: Some((80.0, now)),
        slicer_grams: Some(55.0),
        progress: 0.3,
    };
    used(pool, bracket, percents(76.0)).await;
    assert_eq!(
        prints(&service, tagged).await,
        (vec![print("Bracket", "printing", json!(40.0))], 760.0),
        "4% of 1000 g so far, not the slicer's figure"
    );
    used(pool, bracket, percents(74.0)).await;
    end(pool, bracket, "failed").await;
    assert_eq!(
        prints(&service, tagged).await,
        (vec![print("Bracket", "failed", json!(60.0))], 740.0),
        "only the further drop comes off"
    );
    let failed = &one(&service, tagged).await["prints"][0];
    assert_eq!(
        (failed["printer"].clone(), failed["progress"].clone()),
        (json!("H2D Workshop"), json!(0.3))
    );
    assert_eq!(prints(&service, tagged).await.1, 740.0, "applied once");
    assert_eq!(
        prints(&service, idle).await,
        (vec![], 800.0),
        "a spool the job did not use"
    );
}

#[tokio::test]
async fn a_spool_without_a_percent_loses_the_slicers_grams_only_once_its_print_finished() {
    let (service, ams) = service().await;
    let number = spool(&service, &ams, 3, None).await;
    let pool = &service.pool;
    let slicer = |job| async move {
        let usage = Used {
            position: 3,
            tag: None,
            percents: None,
            slicer_grams: Some(41.5),
            progress: 0.62,
        };
        used(pool, job, usage).await;
    };
    let swatch = job(pool, "Swatch").await;
    slicer(swatch).await;
    end(pool, swatch, "stopped").await;
    let bracket = job(pool, "Bracket").await;
    slicer(bracket).await;
    assert_eq!(
        prints(&service, number).await,
        (
            vec![
                print("Bracket", "printing", Value::Null),
                print("Swatch", "stopped", Value::Null)
            ],
            800.0
        ),
        "nothing while printing, and not measured when stopped"
    );
    end(pool, bracket, "finished").await;
    assert_eq!(
        prints(&service, number).await,
        (
            vec![
                print("Bracket", "finished", json!(41.5)),
                print("Swatch", "stopped", Value::Null)
            ],
            758.5
        )
    );
}

async fn left(pool: &PgPool, number: i64) -> f64 {
    sqlx::query_scalar("select remaining_weight_grams::float8 from spools where number = $1")
        .bind(number)
        .fetch_one(pool)
        .await
        .expect("left")
}

async fn applied(pool: &PgPool) -> PgListener {
    let mut listener = PgListener::connect_with(pool).await.expect("listener");
    listener.listen("print_usage").await.expect("listen");
    listener
}

#[tokio::test]
async fn a_notice_applies_usage_at_once_and_a_service_starting_late_applies_what_it_missed() {
    let postgres = test_support::migrated_by_prism3d().await;
    let pool = postgres.pool.clone();
    workshop(&pool).await;
    let first = support::service_on(postgres).await;
    let ams = ams(&first).await;
    let number = spool(&first, &ams, 1, Some(TAG)).await;
    let mut notices = applied(&pool).await;
    let bracket = job(&pool, "Bracket").await;
    let usage = |now| Used {
        position: 1,
        tag: Some(TAG),
        percents: Some((80.0, now)),
        slicer_grams: None,
        progress: 0.5,
    };
    used(&pool, bracket, usage(79.0)).await;
    sqlx::query("select pg_notify('job_usage', $1)")
        .bind(bracket.to_string())
        .execute(&pool)
        .await
        .expect("notify");
    tokio::time::timeout(Duration::from_secs(10), notices.recv())
        .await
        .expect("the notice did not apply the usage")
        .expect("notice");
    assert_eq!(left(&pool, number).await, 790.0, "nobody read the spool");

    // The job ends with no notice, so only a service starting now applies it.
    used(&pool, bracket, usage(77.0)).await;
    end(&pool, bracket, "finished").await;
    // A second service starting on the same database applies it before anyone asks.
    let _second = support::service_on_shared(&first).await;
    tokio::time::timeout(Duration::from_secs(10), notices.recv())
        .await
        .expect("the service did not apply the usage at start")
        .expect("notice");
    assert_eq!(left(&pool, number).await, 770.0);
}
