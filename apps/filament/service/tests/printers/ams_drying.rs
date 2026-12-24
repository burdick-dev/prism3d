//! Drying entries use retained occupancy and participation, not the spool currently in a slot.

use crate::{
    material_facts::{DryingSpot, Location, Presence, append, observed, occupancy, rfid},
    support,
};

use chrono::{DateTime, TimeDelta, Utc};
use reqwest::Method;
use serde_json::{Value, json};
use support::{BASIC_RED, Service};
use uuid::Uuid;

const H3C: Uuid = Uuid::from_u128(3);
const SERIAL: &str = "3H0000000000001";
const TAG: &str = "A1B2C3D4E5F60718293A4B5C6D7E8F90";

async fn service() -> (Service, Value) {
    let service = support::service().await;
    sqlx::query("insert into printers (id, name, model) values ($1, 'h3c', 'H2C')")
        .bind(H3C)
        .execute(&service.machines_pool)
        .await
        .expect("printer");
    sqlx::query(
        "insert into printer_positions (printer_id, holder, unit_id, unit_serial, unit_model,
         position, loaded, material) select $1, 'ams:32', 32, $2, 'AMS 3H', n, true, 'PLA'
         from generate_series(1, 9) n",
    )
    .bind(H3C)
    .bind(SERIAL)
    .execute(&service.machines_pool)
    .await
    .expect("positions");
    let places = service.get("/api/filament/places").await;
    let ams = places["places"]
        .as_array()
        .expect("places")
        .iter()
        .find(|place| place["kind"] == "ams")
        .expect("the AMS")["code"]
        .clone();
    (service, ams)
}

async fn spool(service: &Service, ams: &Value, position: i32) -> String {
    service
        .add(json!({
            "color_id": BASIC_RED,
            "starting_weight_grams": 1000,
            "bought_as": "refill",
            "place": ams,
            "position": position,
        }))
        .await
}

fn drying_spot(
    run: Uuid,
    slot: i32,
    present_from: DateTime<Utc>,
    tag: Option<&str>,
) -> DryingSpot<'_> {
    DryingSpot {
        id: Uuid::new_v4(),
        run,
        location: Location {
            machine: H3C,
            holder: "ams:32",
            serial: Some(SERIAL),
            slot,
        },
        unit_name: "AMS 3H",
        tag,
        present_from,
    }
}

fn loaded(spot: &DryingSpot<'_>) -> Value {
    occupancy(
        spot.location,
        spot.present_from,
        Presence::Loaded(spot.tag.map(rfid)),
    )
}

async fn drying(service: &Service, code: &str) -> Vec<Value> {
    let spool = service.get(&format!("/api/filament/spools/{code}")).await;
    spool["drying"].as_array().expect("drying").clone()
}

#[tokio::test]
async fn each_spool_shows_its_own_participation_in_the_same_ams_run() {
    let (service, ams) = service().await;
    let tagged = spool(&service, &ams, 6).await;
    service.tag(&tagged, TAG).await;
    let untagged = spool(&service, &ams, 8).await;
    let elsewhere = spool(&service, &ams, 1).await;
    let started = observed(&service.machines_pool).await;
    let run = Uuid::new_v4();
    let six = drying_spot(run, 6, started, Some(TAG));
    let eight = drying_spot(run, 8, started + TimeDelta::hours(1), None);
    append(
        &service.machines_pool,
        &[loaded(&six), six.fact(1, None, Some(55))],
    )
    .await;

    let running = drying(&service, &tagged).await;
    assert_eq!(running.len(), 1);
    assert_eq!(running[0]["from_ams"], true);
    assert_eq!(running[0]["unit"], "AMS 3H");
    assert_eq!(running[0]["place"]["name"], "h3c A");
    assert_eq!(running[0]["temperature_celsius"], 55);
    assert_eq!(running[0]["hours"], Value::Null);

    let end = Some(started + TimeDelta::hours(2));
    let finished = six.fact(2, end, Some(55));
    append(
        &service.machines_pool,
        &[
            finished.clone(),
            loaded(&eight),
            eight.fact(1, end, Some(55)),
            finished,
        ],
    )
    .await;
    let first = drying(&service, &tagged).await;
    let later = drying(&service, &untagged).await;
    assert_eq!(first.len(), 1, "revisions update the original entry");
    assert_eq!(first[0]["id"], running[0]["id"]);
    assert_eq!(first[0]["hours"], 2.0);
    assert_eq!(later.len(), 1);
    assert_eq!(later[0]["hours"], 1.0);
    assert_eq!(later[0]["spools"][0]["code"], untagged);
    assert!(drying(&service, &elsewhere).await.is_empty());
}

#[tokio::test]
async fn delayed_drying_credits_the_recorded_visit_not_the_replacement_in_the_slot() {
    let (service, ams) = service().await;
    let first = spool(&service, &ams, 6).await;
    let spot = drying_spot(
        Uuid::new_v4(),
        6,
        observed(&service.machines_pool).await,
        None,
    );
    let (status, body) = service
        .send(
            Method::PUT,
            &format!("/api/filament/spools/{first}/place"),
            Some(json!({ "place": null })),
        )
        .await;
    assert_eq!(status, 200, "{body}");
    let replacement = spool(&service, &ams, 6).await;

    append(
        &service.machines_pool,
        &[
            loaded(&spot),
            spot.fact(1, Some(spot.present_from + TimeDelta::hours(2)), Some(55)),
        ],
    )
    .await;
    let entries = drying(&service, &first).await;
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0]["hours"], 2.0);
    assert!(drying(&service, &replacement).await.is_empty());
}

#[tokio::test]
async fn a_drying_fact_without_retained_occupancy_does_not_credit_a_placed_spool() {
    let (service, ams) = service().await;
    let here = spool(&service, &ams, 6).await;
    let spot = drying_spot(
        Uuid::new_v4(),
        6,
        observed(&service.machines_pool).await,
        None,
    );
    append(&service.machines_pool, &[spot.fact(1, None, Some(55))]).await;

    assert!(drying(&service, &here).await.is_empty());
    let retained: i64 = crate::owner_sql!(
        &service.pool,
        sqlx::query_scalar("select count(*) from drying_entries where ams_spot_id = $1")
            .bind(spot.id),
        fetch_one
    )
    .expect("retained interval");
    assert_eq!(
        retained, 1,
        "the interval arrived but cannot identify a spool"
    );
}

#[tokio::test]
async fn a_spool_that_left_before_a_known_target_keeps_its_own_unknown_target() {
    let (service, ams) = service().await;
    let first = spool(&service, &ams, 6).await;
    let second = spool(&service, &ams, 8).await;
    let started = observed(&service.machines_pool).await;
    let run = Uuid::new_v4();
    let six = drying_spot(run, 6, started, None);
    let eight = drying_spot(run, 8, started, None);
    let end = started + TimeDelta::hours(2);
    append(
        &service.machines_pool,
        &[
            loaded(&six),
            loaded(&eight),
            six.fact(1, Some(end), None),
            eight.fact(1, None, Some(65)),
        ],
    )
    .await;

    let ended = drying(&service, &first).await;
    let ongoing = drying(&service, &second).await;
    assert_eq!(ended[0]["hours"], 2.0);
    assert_eq!(ended[0]["temperature_celsius"], Value::Null);
    assert_eq!(ongoing[0]["hours"], Value::Null);
    assert_eq!(ongoing[0]["temperature_celsius"], 65);
}

#[tokio::test]
async fn a_person_cannot_edit_a_drying_entry_recorded_by_machines() {
    let (service, ams) = service().await;
    let here = spool(&service, &ams, 6).await;
    let spot = drying_spot(
        Uuid::new_v4(),
        6,
        observed(&service.machines_pool).await,
        None,
    );
    append(
        &service.machines_pool,
        &[loaded(&spot), spot.fact(1, None, Some(55))],
    )
    .await;
    let entries = drying(&service, &here).await;
    let id = entries[0]["id"].as_str().expect("drying entry id");

    let (status, body) = service
        .send(
            Method::PATCH,
            &format!("/api/filament/drying/{id}"),
            Some(json!({ "temperature_celsius": 50, "hours": 7, "started_at": "2025-12-08T13:00:00Z" })),
        )
        .await;
    assert_eq!(status, 409, "{body}");
    assert_eq!(drying(&service, &here).await, entries);
}
