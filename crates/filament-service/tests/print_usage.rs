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
        .expect("the AMS")["code"]
        .clone()
}

/// A 1000 g spool of Basic Red with 800 g left in AMS position `position`, with the RFID tag `tag`.
async fn spool(service: &Service, ams: &Value, position: i32, tag: Option<&str>) -> String {
    let code = service
        .add(json!({
            "color_id": BASIC_RED,
            "starting_weight_grams": 1000,
            "remaining_weight_grams": 800,
            "bought_as": "refill",
            "place": ams,
            "position": position,
        }))
        .await;
    if let Some(tag) = tag {
        service.tag(&code, tag).await;
    }
    code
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
         slicer_grams = excluded.slicer_grams, progress = excluded.progress, updated_at = now()",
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

async fn one(service: &Service, code: &str) -> Value {
    service.get(&format!("/api/filament/spools/{code}")).await
}

/// The spool's Recent prints as (name, state, grams), and what is left of it.
async fn prints(service: &Service, code: &str) -> (Vec<(String, String, Value)>, f64) {
    let spool = one(service, code).await;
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
        prints(&service, &tagged).await,
        (vec![print("Bracket", "printing", json!(40.0))], 760.0),
        "4% of 1000 g so far, not the slicer's figure"
    );
    used(pool, bracket, percents(74.0)).await;
    end(pool, bracket, "failed").await;
    assert_eq!(
        prints(&service, &tagged).await,
        (vec![print("Bracket", "failed", json!(60.0))], 740.0),
        "only the further drop comes off"
    );
    let failed = &one(&service, &tagged).await["prints"][0];
    assert_eq!(
        (failed["printer"].clone(), failed["progress"].clone()),
        (json!("H2D Workshop"), json!(0.3))
    );
    assert_eq!(prints(&service, &tagged).await.1, 740.0, "applied once");
    assert_eq!(
        prints(&service, &idle).await,
        (vec![], 800.0),
        "a spool the job did not use"
    );
}

#[tokio::test]
async fn a_spool_without_a_percent_loses_the_slicers_grams_only_once_its_print_finished() {
    let (service, ams) = service().await;
    let code = spool(&service, &ams, 3, None).await;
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
        prints(&service, &code).await,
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
        prints(&service, &code).await,
        (
            vec![
                print("Bracket", "finished", json!(41.5)),
                print("Swatch", "stopped", Value::Null)
            ],
            758.5
        )
    );
}

async fn left(pool: &PgPool, code: &str) -> f64 {
    sqlx::query_scalar("select remaining_weight_grams::float8 from spools where code = $1")
        .bind(code)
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
    let code = spool(&first, &ams, 1, Some(TAG)).await;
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
    assert_eq!(left(&pool, &code).await, 790.0, "nobody read the spool");

    // The job ends with no notice, so only a service starting now applies it.
    used(&pool, bracket, usage(77.0)).await;
    end(&pool, bracket, "finished").await;
    // A second service starting on the same database applies it before anyone asks.
    let _second = support::service_on_shared(&first).await;
    tokio::time::timeout(Duration::from_secs(10), notices.recv())
        .await
        .expect("the service did not apply the usage at start")
        .expect("notice");
    assert_eq!(left(&pool, &code).await, 770.0);
}

/// A 1000 g spool of Basic Red with `left` grams in `place` at `position`, without a tag.
async fn spool_with(service: &Service, place: &Value, position: Option<i32>, left: i64) -> String {
    service
        .add(json!({
            "color_id": BASIC_RED,
            "starting_weight_grams": 1000,
            "remaining_weight_grams": left,
            "bought_as": "refill",
            "place": place,
            "position": position,
        }))
        .await
}

fn slicer(position: i32, grams: f64) -> Used {
    Used {
        position,
        tag: None,
        percents: None,
        slicer_grams: Some(grams),
        progress: 0.5,
    }
}

#[tokio::test]
async fn a_print_keeps_its_spool_when_its_printer_is_removed_before_it_is_applied() {
    let (service, _) = service().await;
    let pool = &service.pool;
    sqlx::query(
        "insert into printer_positions (printer_id, holder, label, position, loaded, material) \
         values ($1, 'external', 'External', 1, true, 'PLA')",
    )
    .bind(H2D)
    .execute(pool)
    .await
    .expect("holder");
    let places = service.get("/api/filament/places").await;
    let holder = places["places"]
        .as_array()
        .expect("places")
        .iter()
        .find(|place| place["kind"] == "external")
        .expect("the holder")["code"]
        .clone();
    let code = spool_with(&service, &holder, None, 800).await;
    let bracket = job(pool, "Bracket").await;
    sqlx::query(
        "insert into job_usage (job_id, printer_id, holder, position, fed, slicer_grams) \
         values ($1, $2, 'external', 1, true, 41.5)",
    )
    .bind(bracket)
    .bind(H2D)
    .execute(pool)
    .await
    .expect("usage");
    assert_eq!(
        prints(&service, &code).await.0.len(),
        1,
        "listed while printing"
    );
    end(pool, bracket, "finished").await;
    sqlx::query("delete from printers where id = $1")
        .bind(H2D)
        .execute(pool)
        .await
        .expect("printer removed");
    assert_eq!(
        prints(&service, &code).await,
        (vec![print("Bracket", "finished", json!(41.5))], 758.5)
    );
}

#[tokio::test]
async fn a_spot_with_no_spool_when_the_job_is_first_seen_charges_none_put_there_later() {
    let (service, ams) = service().await;
    let pool = &service.pool;
    let bracket = job(pool, "Bracket").await;
    used(pool, bracket, slicer(4, 41.5)).await;
    let elsewhere = spool_with(&service, &ams, Some(3), 800).await;
    // Seen with position 4 empty; a spool put there afterwards was not the one printing.
    one(&service, &elsewhere).await;
    let later = spool_with(&service, &ams, Some(4), 800).await;
    end(pool, bracket, "finished").await;
    assert_eq!(prints(&service, &later).await, (vec![], 800.0));
}

#[tokio::test]
async fn a_spool_at_0_g_gets_back_only_what_was_taken_off_it() {
    let (service, ams) = service().await;
    let pool = &service.pool;
    let code = spool_with(&service, &ams, Some(2), 20).await;
    service.tag(&code, TAG).await;
    let bracket = job(pool, "Bracket").await;
    let percents = |now| Used {
        position: 2,
        tag: Some(TAG),
        percents: Some((80.0, now)),
        slicer_grams: None,
        progress: 0.5,
    };
    used(pool, bracket, percents(76.0)).await;
    assert_eq!(prints(&service, &code).await.1, 0.0, "40 g used, 20 g left");
    used(pool, bracket, percents(77.0)).await;
    assert_eq!(
        prints(&service, &code).await,
        (vec![print("Bracket", "printing", json!(30.0))], 0.0),
        "30 g used still leaves nothing"
    );
}

#[tokio::test]
async fn two_prints_share_the_spools_remaining_weight_in_order() -> sqlx::Result<()> {
    let (service, ams) = service().await;
    let pool = &service.pool;
    let number = spool_with(&service, &ams, Some(3), 60).await;
    let mut pause = pool.begin().await?;
    sqlx::query("select pg_advisory_xact_lock(hashtext('filament: print usage'))")
        .execute(&mut *pause)
        .await?;
    let first = job(pool, "Bracket").await;
    used(pool, first, slicer(3, 40.0)).await;
    end(pool, first, "finished").await;
    let second = job(pool, "Cover").await;
    used(pool, second, slicer(3, 50.0)).await;
    end(pool, second, "finished").await;
    pause.commit().await?;

    let (recent, left) = prints(&service, &number).await;
    assert_eq!(left, 0.0);
    assert_eq!(
        recent,
        [
            print("Cover", "finished", json!(50.0)),
            print("Bracket", "finished", json!(40.0)),
        ]
    );
    let taken: Vec<f64> = sqlx::query_scalar(
        "select sp.taken::float8 from spool_prints sp join jobs j on j.id = sp.job_id \
         order by j.started_at",
    )
    .fetch_all(pool)
    .await?;
    assert_eq!(taken, [40.0, 20.0]);
    assert_eq!(prints(&service, &number).await, (recent, left));
    Ok(())
}

#[tokio::test]
async fn slicer_grams_no_print_uses_are_not_measured_and_hold_up_nothing() {
    let (service, ams) = service().await;
    let pool = &service.pool;
    let code = spool_with(&service, &ams, Some(3), 800).await;
    let other = spool_with(&service, &ams, Some(4), 800).await;
    let bracket = job(pool, "Bracket").await;
    used(pool, bracket, slicer(3, 1_000_000_000.0)).await;
    end(pool, bracket, "finished").await;
    assert_eq!(
        prints(&service, &code).await,
        (vec![print("Bracket", "finished", Value::Null)], 800.0)
    );
    assert_eq!(
        prints(&service, &other).await.1,
        800.0,
        "other spools still read"
    );
}

#[tokio::test]
async fn the_slicers_grams_read_after_the_job_ended_are_still_taken_off() {
    let (service, ams) = service().await;
    let pool = &service.pool;
    let code = spool_with(&service, &ams, Some(3), 800).await;
    let bracket = job(pool, "Bracket").await;
    let mut late = slicer(3, 41.5);
    late.slicer_grams = None;
    used(pool, bracket, late).await;
    end(pool, bracket, "finished").await;
    assert_eq!(
        prints(&service, &code).await,
        (vec![print("Bracket", "finished", Value::Null)], 800.0)
    );
    used(pool, bracket, slicer(3, 41.5)).await;
    assert_eq!(
        prints(&service, &code).await,
        (vec![print("Bracket", "finished", json!(41.5))], 758.5)
    );
}

/// A print moved to a replacement when its spool is deleted keeps the starting weight it was
/// charged from: a later correction takes off the replacement only the difference, worked out
/// from the deleted spool's 1000 g, never from the replacement's own 500 g (ADR 0021).
#[tokio::test]
async fn a_print_moved_by_a_delete_is_corrected_by_the_difference_from_its_own_weights() {
    let (service, ams) = service().await;
    let tagged = spool(&service, &ams, 1, Some(TAG)).await;
    let replacement = service
        .add(json!({
            "color_id": BASIC_RED,
            "starting_weight_grams": 500,
            "bought_as": "refill",
        }))
        .await;
    let pool = &service.pool;
    let bracket = job(pool, "Bracket").await;
    let percents = |now| Used {
        position: 1,
        tag: Some(TAG),
        percents: Some((80.0, now)),
        slicer_grams: None,
        progress: 0.3,
    };
    used(pool, bracket, percents(76.0)).await;
    assert_eq!(prints(&service, &tagged).await.1, 760.0);

    let path = format!("/api/filament/spools/{tagged}?replacement={replacement}");
    let (status, body) = service.send(reqwest::Method::DELETE, &path, None).await;
    assert_eq!(status, 204, "{body}");
    assert_eq!(
        prints(&service, &replacement).await,
        (vec![print("Bracket", "printing", json!(40.0))], 460.0),
        "the print and its 40 g moved"
    );
    used(pool, bracket, percents(74.0)).await;
    assert_eq!(
        prints(&service, &replacement).await,
        (vec![print("Bracket", "printing", json!(60.0))], 440.0),
        "2% more of the deleted 1000 g spool, not of the replacement's 500 g"
    );
}
