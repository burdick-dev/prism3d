//! An AMS first reported without a serial number and later with one stays one place (ADR 0019):
//! the place takes the serial and keeps its id, name, spools and what was recorded in it. The
//! printer service writes `printer_positions`, `ams_drying_*` and `job_usage`; these tests write
//! its rows directly.

// These tests need only part of the shared service helper.
#[allow(dead_code)]
mod support;

use filament_service::MIGRATION_HISTORY;
use serde_json::Value;
use serde_json::json;
use sqlx::PgPool;
use support::BASIC_RED;
use support::Service;
use support::service;
use support::service_on;
use uuid::Uuid;

const H2D: Uuid = Uuid::from_u128(1);
const X1C: Uuid = Uuid::from_u128(2);
const SERIAL: &str = "19C06A510600123";
const TAG: &str = "A1B2C3D4E5F60718293A4B5C6D7E8F90";

async fn printer(pool: &PgPool, id: Uuid, name: &str) {
    sqlx::query("insert into printers (id, name, model) values ($1, $2, $2)")
        .bind(id)
        .bind(name)
        .execute(pool)
        .await
        .expect("printer");
}

/// The printer's AMS unit 0 with four loaded positions, seen an hour ago, as the printer service
/// writes them: with `serial`, or without one.
async fn ams(pool: &PgPool, printer: Uuid, serial: Option<&str>) {
    sqlx::query(
        "insert into printer_positions (printer_id, holder, unit_id, unit_serial, unit_model, \
         position, loaded, material, seen_at) \
         select $1, 'ams:0', 0, $2, 'AMS 2 Pro', n, true, 'PLA', now() - interval '1 hour' \
         from generate_series(1, 4) n \
         on conflict (printer_id, holder, position) do update \
         set unit_serial = excluded.unit_serial, attached = true",
    )
    .bind(printer)
    .bind(serial)
    .execute(pool)
    .await
    .expect("positions");
}

/// What the printer service writes when the printer stops reporting its unit 0.
async fn unplug(pool: &PgPool, printer: Uuid) {
    sqlx::query("update printer_positions set attached = false where printer_id = $1")
        .bind(printer)
        .execute(pool)
        .await
        .expect("unplug");
}

/// Each AMS place as (name, serial, printer), by name.
async fn units(service: &Service) -> Vec<(String, Option<String>, Uuid)> {
    service.get("/api/filament/places").await;
    sqlx::query_as(
        "select name, unit_serial, printer_id from places where kind = 'ams' order by name",
    )
    .fetch_all(&service.pool)
    .await
    .expect("units")
}

async fn ams_code(service: &Service) -> Value {
    let places = service.get("/api/filament/places").await;
    let ams: Vec<&Value> = places["places"]
        .as_array()
        .expect("places")
        .iter()
        .filter(|place| place["kind"] == "ams")
        .collect();
    assert_eq!(ams.len(), 1, "one AMS: {ams:?}");
    ams[0]["code"].clone()
}

async fn spool(service: &Service, place: Option<&Value>, position: Option<i32>) -> String {
    service
        .add(json!({
            "color_id": BASIC_RED,
            "starting_weight_grams": 1000,
            "remaining_weight_grams": 800,
            "bought_as": "refill",
            "place": place,
            "position": position,
        }))
        .await
}

async fn one(service: &Service, code: &str) -> Value {
    service.get(&format!("/api/filament/spools/{code}")).await
}

/// A drying run of the H2D's unit 0, started three hours ago, as the printer service records it,
/// with the spot of AMS position 2 from its start.
async fn drying_run(pool: &PgPool) -> Uuid {
    let run = Uuid::new_v4();
    sqlx::query(
        "insert into ams_drying_runs (id, printer_id, holder, unit_id, unit_serial, unit_name, \
         started_at, temperature_celsius) \
         values ($1, $2, 'ams:0', 0, null, 'AMS 2 Pro', now() - interval '3 hours', 55)",
    )
    .bind(run)
    .bind(H2D)
    .execute(pool)
    .await
    .expect("run");
    spot(pool, run, 2).await;
    run
}

async fn spot(pool: &PgPool, run: Uuid, position: i32) {
    sqlx::query(
        "insert into ams_drying_spots (id, run_id, position, present_from, material) \
         values (gen_random_uuid(), $1, $2, now() - interval '2 hours', 'PLA')",
    )
    .bind(run)
    .bind(position)
    .execute(pool)
    .await
    .expect("spot");
}

/// A finished job on the H2D whose slicer fed 40 g from AMS position `position`, recorded with
/// the unit's `serial`, or without one.
async fn finished_job(pool: &PgPool, position: i32, serial: Option<&str>) {
    let job = Uuid::new_v4();
    sqlx::query(
        "insert into jobs (id, printer_id, name, printer_name, ended_at) \
         values ($1, $2, 'Bracket', 'H2D', now())",
    )
    .bind(job)
    .bind(H2D)
    .execute(pool)
    .await
    .expect("job");
    sqlx::query(
        "insert into job_events (id, job_id, kind, occurred_at) \
         values (gen_random_uuid(), $1, 'finished', now())",
    )
    .bind(job)
    .execute(pool)
    .await
    .expect("finished");
    sqlx::query(
        "insert into job_usage (job_id, printer_id, holder, unit_id, unit_serial, position, fed, \
         slicer_grams, progress) values ($1, $2, 'ams:0', 0, $3, $4, true, 40, 1)",
    )
    .bind(job)
    .bind(H2D)
    .bind(serial)
    .bind(position)
    .execute(pool)
    .await
    .expect("usage");
}

fn drying_place(spool: &Value) -> Value {
    spool["drying"][0]["place"]["name"].clone()
}

#[tokio::test]
async fn an_ams_that_reports_its_serial_later_keeps_its_place_and_what_was_recorded_in_it() {
    let service = service().await;
    let pool = &service.pool;
    printer(pool, H2D, "H2D").await;
    ams(pool, H2D, None).await;
    let place = ams_code(&service).await;
    let dried = spool(&service, Some(&place), Some(2)).await;
    let later = spool(&service, Some(&place), Some(3)).await;
    let run = drying_run(pool).await;
    assert_eq!(drying_place(&one(&service, &dried).await), "H2D A");

    // The printer reports the unit's serial now, and the printer service adds it to the run.
    ams(pool, H2D, Some(SERIAL)).await;
    sqlx::query("update ams_drying_runs set unit_serial = $1 where id = $2")
        .bind(SERIAL)
        .bind(run)
        .execute(pool)
        .await
        .expect("run serial");
    spot(pool, run, 3).await;
    finished_job(pool, 2, Some(SERIAL)).await;
    let tagged = spool(&service, None, None).await;
    service.tag(&tagged, TAG).await;
    service.reads(H2D, "ams:0", 4, Some(TAG)).await;

    assert_eq!(
        units(&service).await,
        [("H2D A".to_string(), Some(SERIAL.to_string()), H2D)],
        "one AMS, which took the serial"
    );
    assert_eq!(ams_code(&service).await, place, "it keeps its code");
    let dried = one(&service, &dried).await;
    assert_eq!(dried["place"]["path"], "H2D A, position 2");
    assert_eq!(drying_place(&dried), "H2D A");
    assert_eq!(
        (
            dried["prints"][0]["grams"].clone(),
            dried["remaining_grams"].clone()
        ),
        (json!(40.0), json!(760.0)),
        "a print recorded with the serial finds the spool in its position"
    );
    assert_eq!(
        drying_place(&one(&service, &later).await),
        "H2D A",
        "a spot recorded with the serial is in the same place"
    );
    assert_eq!(
        one(&service, &tagged).await["place"]["path"],
        "H2D A, position 4",
        "a tag read with the serial moves its spool into the same place"
    );
}

#[tokio::test]
async fn only_an_ams_place_without_a_serial_takes_one_and_another_serial_is_another_ams() {
    let service = service().await;
    let pool = &service.pool;
    printer(pool, X1C, "X1C").await;
    printer(pool, H2D, "H2D").await;
    ams(pool, X1C, Some("MOVED")).await;
    ams(pool, H2D, None).await;
    units(&service).await;

    // The X1C's AMS moves to the H2D's port: it keeps its own place, and the H2D's stays apart.
    unplug(pool, X1C).await;
    ams(pool, H2D, Some("MOVED")).await;
    assert_eq!(
        units(&service).await,
        [
            ("H2D A".to_string(), None, H2D),
            ("X1C A".to_string(), Some("MOVED".to_string()), H2D),
        ]
    );

    ams(pool, H2D, Some(SERIAL)).await;
    units(&service).await;
    ams(pool, H2D, Some("SWAPPED")).await;
    assert_eq!(
        units(&service).await,
        [
            ("H2D A".to_string(), Some(SERIAL.to_string()), H2D),
            ("H2D A 2".to_string(), Some("SWAPPED".to_string()), H2D),
            ("X1C A".to_string(), Some("MOVED".to_string()), H2D),
        ],
        "the first serial in the port takes its place; a unit swapped in later is new"
    );
}

#[tokio::test]
async fn a_print_recorded_before_the_serial_came_finds_the_place_that_took_it() {
    let service = service().await;
    let pool = &service.pool;
    printer(pool, H2D, "H2D").await;
    ams(pool, H2D, None).await;
    let place = ams_code(&service).await;
    let fed = spool(&service, Some(&place), Some(2)).await;

    // The place takes the serial before a job the printer service recorded without it is read.
    ams(pool, H2D, Some(SERIAL)).await;
    units(&service).await;
    finished_job(pool, 2, None).await;
    let fed = one(&service, &fed).await;
    assert_eq!(
        (
            fed["prints"][0]["grams"].clone(),
            fed["remaining_grams"].clone()
        ),
        (json!(40.0), json!(760.0))
    );

    ams(pool, H2D, None).await;
    assert_eq!(
        units(&service).await,
        [("H2D A".to_string(), Some(SERIAL.to_string()), H2D)],
        "a report that leaves the serial out once is still the same AMS"
    );
    let places = service.get("/api/filament/places").await;
    let ams = places["places"]
        .as_array()
        .expect("places")
        .iter()
        .find(|p| p["kind"] == "ams");
    assert_eq!(
        ams.expect("the AMS")["attached"],
        true,
        "and it is still attached"
    );
}

/// Rows an older service left: the H2D's AMS as a place without a serial and a later one with it,
/// both with a spool in position 2, and the X1C's port with a place without a serial and two with.
/// The H2D's AMS reports that only position 2 is loaded, a report the second place has applied;
/// the first place's spool in position 2 was put there after it.
const DUPLICATES: [&str; 11] = [
    "insert into printers (id, name, model) values \
     ('00000000-0000-0000-0000-000000000001', 'H2D', 'H2D'), \
     ('00000000-0000-0000-0000-000000000002', 'X1C', 'X1C')",
    "insert into places (id, kind, name, printer_id, unit_id, unit_serial, unit_model, \
     position_count, created_at) values \
     ('00000000-0000-0000-0000-00000000000a', 'ams', 'H2D A', \
      '00000000-0000-0000-0000-000000000001', 0, null, null, 4, now() - interval '2 days'), \
     ('00000000-0000-0000-0000-00000000000b', 'ams', 'H2D A 2', \
      '00000000-0000-0000-0000-000000000001', 0, '19C06A510600123', 'AMS 2 Pro', 4, \
      now() - interval '1 day'), \
     ('00000000-0000-0000-0000-000000000014', 'ams', 'X1C A', \
      '00000000-0000-0000-0000-000000000002', 0, null, null, 4, now() - interval '3 days'), \
     ('00000000-0000-0000-0000-000000000015', 'ams', 'X1C A 2', \
      '00000000-0000-0000-0000-000000000002', 0, 'ONE', null, 4, now() - interval '2 days'), \
     ('00000000-0000-0000-0000-000000000016', 'ams', 'X1C A 3', \
      '00000000-0000-0000-0000-000000000002', 0, 'TWO', null, 4, now() - interval '1 day')",
    "insert into spools (id, place_id, position, remaining_weight_grams, starting_weight_grams, \
     catalog_id, bought_as) values \
     (gen_random_uuid(), '00000000-0000-0000-0000-00000000000a', 1, 800, 1000, \
      '0f6c2f6e-0001-4000-8000-000000000001', 'refill'), \
     (gen_random_uuid(), '00000000-0000-0000-0000-00000000000a', 2, 500, 1000, \
      '0f6c2f6e-0001-4000-8000-000000000001', 'refill'), \
     (gen_random_uuid(), '00000000-0000-0000-0000-00000000000b', 2, 800, 1000, \
      '0f6c2f6e-0001-4000-8000-000000000001', 'refill')",
    "update spools set home_place_id = '00000000-0000-0000-0000-00000000000b' where position = 2 and remaining_weight_grams = 800",
    "update printers set place_id = '00000000-0000-0000-0000-00000000000b' where name = 'H2D'",
    "insert into drying_entries (id, place_id, place_kind, started_at, ams_spot_id) values \
     (gen_random_uuid(), '00000000-0000-0000-0000-00000000000b', 'ams', now(), gen_random_uuid())",
    "insert into printer_reports_applied (place_id, position, seen_at) values \
     ('00000000-0000-0000-0000-00000000000a', 1, '2026-12-12 10:00:00+00'), \
     ('00000000-0000-0000-0000-00000000000b', 1, '2026-12-12 11:00:00+00'), \
     ('00000000-0000-0000-0000-00000000000b', 2, '2026-12-12 11:00:00+00')",
    "insert into place_climate_bindings (place_id, revision, device_id, device_name, source, \
     source_id, humidity) values ('00000000-0000-0000-0000-00000000000b', gen_random_uuid(), \
     'ams', 'AMS', 'home_assistant', gen_random_uuid(), 'sensor.ams_humidity')",
    "insert into printer_positions (printer_id, holder, unit_id, unit_serial, unit_model, \
     position, loaded, seen_at) select '00000000-0000-0000-0000-000000000001', 'ams:0', 0, \
     '19C06A510600123', 'AMS 2 Pro', n, n = 2, '2026-12-12 11:00:00+00' from generate_series(1, 4) n",
    "update spools set placed_at = '2026-12-12 09:00:00+00'",
    "update spools set placed_at = '2026-12-12 12:00:00+00' where remaining_weight_grams = 500",
];

#[tokio::test]
async fn an_ams_already_split_in_two_is_merged_into_its_first_place() {
    let postgres = test_support::migrated_by_prism3d().await;
    let mut before = sqlx::migrate!("./migrations");
    before.dangerous_set_table_name(MIGRATION_HISTORY);
    before
        .run_to(11, &postgres.pool)
        .await
        .expect("migrations to 0011");
    for statement in DUPLICATES {
        sqlx::query(statement)
            .execute(&postgres.pool)
            .await
            .expect(statement);
    }
    let service = service_on(postgres).await;
    let pool = &service.pool;
    let first = Uuid::from_u128(10);
    service.get("/api/filament/places").await;

    let places: Vec<(Uuid, String, Option<String>, Option<String>)> = sqlx::query_as(
        "select id, name, unit_serial, unit_model from places where kind = 'ams' order by name",
    )
    .fetch_all(pool)
    .await
    .expect("places");
    let serial = |serial: &str| Some(serial.to_string());
    assert_eq!(
        places,
        [
            (first, "H2D A".into(), serial(SERIAL), serial("AMS 2 Pro")),
            (Uuid::from_u128(20), "X1C A".into(), None, None),
            (Uuid::from_u128(21), "X1C A 2".into(), serial("ONE"), None),
            (Uuid::from_u128(22), "X1C A 3".into(), serial("TWO"), None),
        ],
        "a port that had two serials is left alone"
    );
    let references: Vec<Option<Uuid>> = sqlx::query_scalar(
        "select place_id from spools where place_id is not null union all select home_place_id from spools \
         where home_place_id is not null union all select place_id from drying_entries \
         union all select place_id from place_climate_bindings \
         union all select place_id from printers where place_id is not null",
    )
    .fetch_all(pool)
    .await
    .expect("references");
    assert_eq!(references, [Some(first); 5]);
    let spots: Vec<(Option<Uuid>, Option<i32>, f64)> = sqlx::query_as(
        "select place_id, position, remaining_weight_grams::float8 from spools \
         order by position nulls last, remaining_weight_grams",
    )
    .fetch_all(pool)
    .await
    .expect("spots");
    assert_eq!(
        spots,
        [
            (Some(first), Some(2), 500.0),
            (None, None, 800.0),
            (None, None, 800.0),
        ],
        "a position both held keeps the spool placed last; the printer's report of position 1 \
         empty is applied again"
    );
    let applied: Vec<(Uuid, i32)> =
        sqlx::query_as("select place_id, position from printer_reports_applied order by position")
            .fetch_all(pool)
            .await
            .expect("applied");
    assert_eq!(
        applied,
        [(first, 1), (first, 2), (first, 3), (first, 4)],
        "the current report is applied to the merged place"
    );
}
