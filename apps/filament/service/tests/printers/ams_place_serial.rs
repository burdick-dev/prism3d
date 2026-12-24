//! An AMS that learns its serial keeps its Filament place, stock and retained history.

use crate::material_facts::{DryingSpot, Location, Presence, append, occupancy, rfid};
use crate::support::{BASIC_RED, Service, service};

use chrono::{DateTime, TimeDelta, Utc};
use prism3d_contracts::machines::usage_v1;
use serde_json::{Value, json};
use sqlx::{PgPool, types::Json};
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

/// The current display of one AMS, independent of the durable facts it emitted.
async fn ams(pool: &PgPool, printer: Uuid, serial: Option<&str>) {
    sqlx::query(
        "insert into printer_positions (printer_id, holder, unit_id, unit_serial, unit_model,
         position, loaded, material)
         select $1, 'ams:0', 0, $2, 'AMS 2 Pro', n, true, 'PLA' from generate_series(1, 4) n
         on conflict (printer_id, holder, position) do update
         set unit_serial = excluded.unit_serial, attached = true",
    )
    .bind(printer)
    .bind(serial)
    .execute(pool)
    .await
    .expect("positions");
}

fn slot(serial: Option<&str>, slot: i32) -> Location<'_> {
    Location {
        machine: H2D,
        holder: "ams:0",
        serial,
        slot,
    }
}

/// Each AMS place as (name, serial, printer), by name.
async fn units(service: &Service) -> Vec<(String, Option<String>, Uuid)> {
    service.catch_up_materials().await;
    crate::owner_sql!(
        &service.pool,
        sqlx::query_as(
            "select name, unit_serial, printer_id from places where kind = 'ams' order by name"
        ),
        fetch_all
    )
    .expect("units")
}

async fn only_ams(service: &Service) -> Value {
    let places = service.get("/api/filament/places").await;
    let ams: Vec<&Value> = places["places"]
        .as_array()
        .expect("places")
        .iter()
        .filter(|place| place["kind"] == "ams")
        .collect();
    assert_eq!(ams.len(), 1, "one AMS: {ams:?}");
    ams[0].clone()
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

async fn anonymous_ams() -> (Service, Value) {
    let service = service().await;
    let pool = &service.machines_pool;
    printer(pool, H2D, "H2D").await;
    ams(pool, H2D, None).await;
    let place = only_ams(&service).await["code"].clone();
    (service, place)
}

/// Retain the planned usage of a completed print with its exact accepted occupancy timestamp.
async fn finished_job(pool: &PgPool, location: Location<'_>, at: DateTime<Utc>) {
    let mut tx = pool.begin().await.expect("Machines transaction");
    let job = Uuid::new_v4();
    sqlx::query(
        "insert into jobs (id, printer_id, name, printer_name, started_at, ended_at)
         values ($1, $2, 'Bracket', 'H2D', $3, $4)",
    )
    .bind(job)
    .bind(location.machine)
    .bind(at)
    .bind(at + TimeDelta::minutes(30))
    .execute(&mut *tx)
    .await
    .expect("job metadata");
    sqlx::query(
        "insert into job_events (id, job_id, kind, occurred_at)
         values (gen_random_uuid(), $1, 'finished', $2)",
    )
    .bind(job)
    .bind(at + TimeDelta::minutes(30))
    .execute(&mut *tx)
    .await
    .expect("completed job");
    let fact = json!({
        "fact": Uuid::new_v4(), "revision": 1, "job": job, "machine": location.machine,
        "payload": {
            "spot": { "holder": location.holder, "slot": location.slot },
            "occupant": { "serial": location.serial, "tag": null, "at": at },
            "percent": null, "grams": 40, "outcome": "finished"
        }
    });
    sqlx::query(
        "with stream as (
             update machines_usage_stream set tail = tail + 1 where singleton returning tail
         )
         insert into machines_usage_changes (position, record_version, payload)
         select tail, $1, $2 from stream",
    )
    .bind(i32::from(usage_v1::VERSION))
    .bind(Json(fact))
    .execute(&mut *tx)
    .await
    .expect("committed usage revision");
    tx.commit().await.expect("Machines commit");
}

#[tokio::test]
async fn an_ams_that_learns_its_serial_keeps_its_place_and_existing_drying_entry() {
    let (service, place) = anonymous_ams().await;
    let pool = &service.machines_pool;
    let dried = spool(&service, Some(&place), Some(2)).await;
    let started = service.observation_time().await;
    let spot = DryingSpot {
        id: Uuid::new_v4(),
        run: Uuid::new_v4(),
        location: slot(None, 2),
        unit_name: "AMS 2 Pro",
        tag: None,
        present_from: started,
    };
    append(
        pool,
        &[
            occupancy(spot.location, started, Presence::Loaded(None)),
            spot.fact(1, None, Some(55)),
        ],
    )
    .await;
    let before = one(&service, &dried).await;
    assert_eq!(before["drying"][0]["place"]["code"], place);

    ams(pool, H2D, Some(SERIAL)).await;
    // The interval closes against its original evidence, not an invented serial on the old fact.
    append(
        pool,
        &[spot.fact(2, Some(started + TimeDelta::hours(2)), Some(55))],
    )
    .await;
    assert_eq!(
        units(&service).await,
        [("H2D A".into(), Some(SERIAL.into()), H2D)]
    );
    assert_eq!(only_ams(&service).await["code"], place);
    let after = one(&service, &dried).await;
    assert_eq!(after["place"]["path"], "H2D A, position 2");
    assert_eq!(after["drying"][0]["id"], before["drying"][0]["id"]);
    assert_eq!(after["drying"][0]["place"]["code"], place);
    assert_eq!(after["drying"][0]["hours"], 2.0);
}

#[tokio::test]
async fn a_tag_read_with_the_new_serial_moves_its_spool_to_the_same_place() {
    let (service, place) = anonymous_ams().await;
    let pool = &service.machines_pool;
    let tagged = spool(&service, None, None).await;
    service.tag(&tagged, TAG).await;
    ams(pool, H2D, Some(SERIAL)).await;
    service.reads(H2D, "ams:0", 4, Some(TAG)).await;
    let seen = service.observation_time().await;
    append(
        pool,
        &[occupancy(
            slot(Some(SERIAL), 4),
            seen,
            Presence::Loaded(Some(rfid(TAG))),
        )],
    )
    .await;

    let after = one(&service, &tagged).await;
    assert_eq!(after["place"]["path"], "H2D A, position 4");
    assert_eq!(after["place"]["code"], place);
}

#[tokio::test]
async fn only_an_ams_place_without_a_serial_takes_one_and_another_serial_is_another_ams() {
    let service = service().await;
    let pool = &service.machines_pool;
    printer(pool, X1C, "X1C").await;
    printer(pool, H2D, "H2D").await;
    ams(pool, X1C, Some("MOVED")).await;
    ams(pool, H2D, None).await;
    units(&service).await;

    // The X1C's AMS moves to the H2D's port: it keeps its own place, and the H2D's stays apart.
    sqlx::query("update printer_positions set attached = false where printer_id = $1")
        .bind(X1C)
        .execute(pool)
        .await
        .expect("unplug");
    ams(pool, H2D, Some("MOVED")).await;
    assert_eq!(
        units(&service).await,
        [
            ("H2D A".into(), None, H2D),
            ("X1C A".into(), Some("MOVED".into()), H2D),
        ]
    );

    ams(pool, H2D, Some(SERIAL)).await;
    units(&service).await;
    ams(pool, H2D, Some("SWAPPED")).await;
    assert_eq!(
        units(&service).await,
        [
            ("H2D A".into(), Some(SERIAL.into()), H2D),
            ("H2D A 2".into(), Some("SWAPPED".into()), H2D),
            ("X1C A".into(), Some("MOVED".into()), H2D),
        ],
        "the first serial in the port takes its place; a unit swapped in later is new"
    );
}

#[tokio::test]
async fn late_print_usage_without_a_serial_charges_the_retained_occupant_after_serial_adoption() {
    let (service, place) = anonymous_ams().await;
    let pool = &service.machines_pool;
    let fed = spool(&service, Some(&place), Some(2)).await;
    let location = slot(None, 2);
    let at = service.observation_time().await;
    append(pool, &[occupancy(location, at, Presence::Loaded(None))]).await;
    service.catch_up_materials().await;

    ams(pool, H2D, Some(SERIAL)).await;
    assert_eq!(only_ams(&service).await["code"], place);
    let replacement = spool(&service, Some(&place), Some(2)).await;
    finished_job(pool, location, at).await;

    let fed = one(&service, &fed).await;
    assert_eq!(fed["prints"][0]["grams"], 40.0);
    assert_eq!(fed["remaining_grams"], 760.0);
    assert_eq!(one(&service, &replacement).await["remaining_grams"], 800.0);
}

#[tokio::test]
async fn a_report_omitting_a_known_serial_keeps_the_same_ams_attached() {
    let (service, place) = anonymous_ams().await;
    let pool = &service.machines_pool;
    ams(pool, H2D, Some(SERIAL)).await;
    assert_eq!(
        units(&service).await,
        [("H2D A".into(), Some(SERIAL.into()), H2D)]
    );

    ams(pool, H2D, None).await;
    let current = only_ams(&service).await;
    assert_eq!(current["attached"], true);
    assert_eq!(current["code"], place);
    assert_eq!(
        units(&service).await,
        [("H2D A".into(), Some(SERIAL.into()), H2D)]
    );
}
