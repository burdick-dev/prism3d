//! The moves a printer sees (ADR 0019, #12): only retained occupancy can move spools, once,
//! unless a person moved them since. Current slot display is independent of that history.

use crate::material_facts::{Location, Presence, append, observed, occupancy, rfid};
use crate::support;

use std::time::Duration;

use chrono::{DateTime, TimeDelta, Utc};
use reqwest::Method;
use serde_json::Value;
use serde_json::json;
use support::BASIC_RED;
use support::Service;
use support::service;
use uuid::Uuid;

const H2D: Uuid = Uuid::from_u128(1);
const X1C: Uuid = Uuid::from_u128(2);
const SERIAL: &str = "19C06A510600123";
const EXTERNAL: &str = "external:255";
const TAG_A: &str = "A1B2C3D4E5F60718293A4B5C6D7E8F90";
const TAG_B: &str = "0718293A4B5C6D7E8F90A1B2C3D4E5F6";
/// Blue Purple, whose colors are #2850E0 and #8E3FC8.
const BLUE_PURPLE: &str = "0f6c2f6e-0001-4000-8000-000000000004";

async fn printer(service: &Service, id: Uuid, name: &str) {
    sqlx::query("insert into printers (id, name, model) values ($1, $2, $2)")
        .bind(id)
        .bind(name)
        .execute(&service.machines_pool)
        .await
        .expect("printer");
}

/// What a printer reports in one spot. `Default` is empty.
#[derive(Default, Clone, Copy)]
struct Content<'a> {
    tag: Option<&'a str>,
    material: Option<&'a str>,
    color: Option<&'a str>,
    brand: Option<&'a str>,
    product: Option<&'a str>,
}

fn tagged(tag: &str) -> Content<'_> {
    Content {
        tag: Some(tag),
        material: Some("PLA"),
        ..Content::default()
    }
}

/// Refresh current display only, without publishing any historical occupancy.
async fn report(service: &Service, printer: Uuid, spot: (Option<&str>, i32), content: Content<'_>) {
    let (holder, position) = spot;
    let unit = holder.is_none().then_some(0);
    sqlx::query(
        "insert into printer_positions (printer_id, holder, unit_id, unit_serial, unit_model, \
         label, position, loaded, material, color, brand, product, tag_kind, tag, seen_at) \
         values ($1, coalesce($2, 'ams:0'), $3, case when $3 is null then null else $4 end, \
         case when $3 is null then null else 'AMS 2 Pro' end, \
         case when $3 is null then 'External right' end, $5, $6, $7, $8, $9, $10, \
         case when $11::text is null then null else 'bambu_rfid' end, $11, now()) \
         on conflict (printer_id, holder, position) do update set attached = true, \
         loaded = excluded.loaded, material = excluded.material, color = excluded.color, \
         brand = excluded.brand, product = excluded.product, tag_kind = excluded.tag_kind, \
         tag = excluded.tag, seen_at = excluded.seen_at",
    )
    .bind(printer)
    .bind(holder)
    .bind(unit)
    .bind(SERIAL)
    .bind(position)
    .bind(content.tag.is_some() || content.material.is_some())
    .bind(content.material)
    .bind(content.color)
    .bind(content.brand)
    .bind(content.product)
    .bind(content.tag)
    .execute(&service.machines_pool)
    .await
    .expect("report");
}

fn location(printer: Uuid, holder: Option<&str>, slot: i32) -> Location<'_> {
    Location {
        machine: printer,
        holder: holder.unwrap_or("ams:0"),
        serial: holder.is_none().then_some(SERIAL),
        slot,
    }
}

async fn publish(service: &Service, at: Location<'_>, presence: Presence<'_>) {
    let seen = observed(&service.machines_pool).await;
    append(&service.machines_pool, &[occupancy(at, seen, presence)]).await;
}

/// An AMS with four empty positions and an external holder.
async fn workshop(service: &Service, printer: Uuid) {
    for position in 1..=4 {
        report(service, printer, (None, position), Content::default()).await;
    }
    report(service, printer, (Some(EXTERNAL), 1), Content::default()).await;
}

async fn places(service: &Service) -> Value {
    service.get("/api/filament/places").await
}

fn place<'a>(places: &'a Value, name: &str) -> &'a Value {
    places["places"]
        .as_array()
        .expect("places")
        .iter()
        .find(|place| place["name"] == name)
        .unwrap_or_else(|| panic!("no place named {name}"))
}

async fn shelf(service: &Service) -> Value {
    let (status, shelf) = service
        .post(
            "/api/filament/places",
            json!({ "name": "Rack", "kind": "shelf" }),
        )
        .await;
    assert_eq!(status, 201, "{shelf}");
    shelf["code"].clone()
}

/// Adds a spool of Basic Red in `place` (at `position` in an AMS), with the RFID tag `tag`.
async fn spool(
    service: &Service,
    place: &Value,
    position: Option<i32>,
    tag: Option<&str>,
) -> String {
    let code = service
        .add(json!({
            "color_id": BASIC_RED,
            "starting_weight_grams": 1000,
            "bought_as": "refill",
            "place": place,
            "position": position,
        }))
        .await;
    if let Some(tag) = tag {
        service.tag(&code, tag).await;
    }
    code
}

async fn one(service: &Service, code: &str) -> Value {
    service.get(&format!("/api/filament/spools/{code}")).await
}

fn last_move(spool: &Value) -> Value {
    spool["history"]
        .as_array()
        .expect("history")
        .iter()
        .rfind(|event| event["kind"] == "moved")
        .map(|event| event["detail"].clone())
        .unwrap_or(Value::Null)
}

fn moves(spool: &Value) -> usize {
    support::kinds(spool)
        .iter()
        .filter(|kind| *kind == "moved")
        .count()
}

/// The service and the H2D's AMS place, with nothing in it.
async fn h2d() -> (Service, Value) {
    let service = service().await;
    printer(&service, H2D, "H2D").await;
    workshop(&service, H2D).await;
    let ams = place(&places(&service).await, "H2D A")["code"].clone();
    (service, ams)
}

#[tokio::test]
async fn a_tagged_spool_the_printer_reads_moves_in_and_the_spool_there_is_not_placed() {
    let (service, ams) = h2d().await;
    let rack = shelf(&service).await;
    let read = spool(&service, &rack, None, Some(TAG_A)).await;
    let there = spool(&service, &ams, Some(3), None).await;

    report(&service, H2D, (None, 3), tagged(TAG_A)).await;
    assert_eq!(
        one(&service, &read).await["place"]["path"],
        "Rack",
        "display is not a move"
    );
    publish(
        &service,
        location(H2D, None, 3),
        Presence::Loaded(Some(rfid(TAG_A))),
    )
    .await;
    let places = places(&service).await;
    let cell: Vec<(String, i64)> = place(&places, "H2D A")["spools"]
        .as_array()
        .expect("spools")
        .iter()
        .map(|chip| {
            (
                chip["code"].as_str().unwrap().to_string(),
                chip["position"].as_i64().unwrap(),
            )
        })
        .collect();
    assert_eq!(cell, [(read.clone(), 3)]);
    let out = &places["not_placed"][0];
    assert_eq!(out["code"], there);
    assert_eq!(out["taken_out"]["from"], "H2D A, position 3");

    let moved = one(&service, &read).await;
    assert_eq!(
        last_move(&moved),
        json!({ "from": "Rack", "to": "H2D A, position 3", "printer": "H2D" }),
        "its history says the printer saw it"
    );
    assert_eq!(moved["home"]["path"], "Rack", "an AMS is not a home");
    assert_eq!(
        last_move(&one(&service, &there).await),
        json!({ "from": "H2D A, position 3", "to": null, "printer": "H2D" })
    );
}

#[tokio::test]
async fn a_spot_reported_empty_leaves_its_spool_not_placed_with_its_return() {
    let (service, ams) = h2d().await;
    let rack = shelf(&service).await;
    let in_ams = spool(&service, &rack, None, None).await;
    let (status, _) = service
        .send(
            Method::PUT,
            &format!("/api/filament/spools/{in_ams}/place"),
            Some(json!({ "place": ams, "position": 2 })),
        )
        .await;
    assert_eq!(status, 200);
    let holder = place(&places(&service).await, "H2D External right")["code"].clone();
    let on_holder = spool(&service, &holder, None, Some(TAG_B)).await;

    let seen = observed(&service.machines_pool).await;
    append(
        &service.machines_pool,
        &[
            occupancy(location(H2D, None, 2), seen, Presence::Empty),
            occupancy(location(H2D, Some(EXTERNAL), 1), seen, Presence::Empty),
        ],
    )
    .await;
    let places = places(&service).await;
    let out = places["not_placed"].as_array().expect("not placed");
    assert_eq!(out.len(), 2, "tagged or not");
    let removed = out
        .iter()
        .find(|chip| chip["code"] == in_ams)
        .expect("AMS spool");
    let taken_out: DateTime<Utc> =
        serde_json::from_value(removed["taken_out"]["at"].clone()).expect("taken out at");
    assert_eq!(
        taken_out.timestamp_micros(),
        seen.timestamp_micros(),
        "taken out when the printer saw it, not when the service applied it"
    );
    assert_eq!(
        last_move(&one(&service, &in_ams).await),
        json!({ "from": "H2D A, position 2", "to": null, "printer": "H2D" }),
        "its history names the position it left"
    );
    assert_eq!(
        last_move(&one(&service, &on_holder).await)["from"],
        "H2D External right"
    );
    let (status, back) = service
        .post(&format!("/api/filament/spools/{in_ams}/return"), json!({}))
        .await;
    assert_eq!(status, 200, "{back}");
    assert_eq!(one(&service, &in_ams).await["place"]["path"], "Rack");
}

#[tokio::test]
async fn a_spot_loaded_with_no_spool_placed_in_it_shows_what_the_printer_reports() {
    let (service, _) = h2d().await;
    let pla = Content {
        material: Some("PLA"),
        color: Some("#FFFFFF"),
        brand: Some("Generic"),
        ..Content::default()
    };
    report(&service, H2D, (None, 1), pla).await;
    assert_eq!(
        place(&places(&service).await, "H2D A")["reported"],
        json!([{ "position": 1, "filament": "White PLA" }]),
        "Places does not call a loaded spot Empty"
    );
}

#[tokio::test]
async fn a_tagged_spool_does_not_hide_a_different_color_when_no_tag_is_read() {
    let (service, ams) = h2d().await;
    let code = spool(&service, &ams, Some(1), Some(TAG_A)).await;
    let pla = Content {
        material: Some("PLA"),
        color: Some("#FFFFFF"),
        ..Content::default()
    };
    report(&service, H2D, (None, 1), pla).await;
    publish(&service, location(H2D, None, 1), Presence::Loaded(None)).await;
    let answer = places(&service).await;
    let unit = place(&answer, "H2D A");
    assert_eq!(
        unit["reported"],
        json!([{ "position": 1, "filament": "White PLA" }])
    );
    assert_eq!(
        unit["spools"][0]["code"], code,
        "color alone cannot move a spool"
    );
}

#[tokio::test]
async fn an_untagged_spool_the_printer_reports_otherwise_stays_and_places_shows_the_mismatch() {
    let (service, ams) = h2d().await;
    let code = spool(&service, &ams, Some(1), None).await;
    let reported = |content| {
        let service = &service;
        async move {
            report(service, H2D, (None, 1), content).await;
            publish(
                service,
                location(H2D, None, 1),
                Presence::Loaded(content.tag.map(rfid)),
            )
            .await;
            place(&places(service).await, "H2D A")["reported"].clone()
        }
    };

    let orange = Content {
        material: Some("PETG"),
        color: Some("#FF8000"),
        brand: Some("Generic"),
        ..Content::default()
    };
    assert_eq!(
        reported(orange).await,
        json!([{ "position": 1, "filament": "Orange PETG" }]),
        "a color the catalog lacks is named by its family"
    );
    let white = Content {
        material: Some("PLA"),
        color: Some("#FFFFFF"),
        brand: Some("Bambu Lab"),
        product: Some("PLA Basic"),
        ..Content::default()
    };
    assert_eq!(
        reported(white).await,
        json!([{ "position": 1, "filament": "Jade White PLA" }]),
        "a color the catalog has is named as the catalog names it"
    );
    let same = Content {
        color: Some("#C3301F"),
        ..white
    };
    assert_eq!(
        reported(same).await,
        json!([]),
        "its own color is no mismatch"
    );
    let unknown_tag = Content {
        tag: Some(TAG_B),
        ..orange
    };
    assert_eq!(
        reported(unknown_tag).await[0]["filament"],
        "Orange PETG",
        "a tag no spool has moves nothing either"
    );

    let spool = one(&service, &code).await;
    assert_eq!(spool["place"]["path"], "H2D A, position 1", "nothing moved");
    assert_eq!(moves(&spool), 0);

    // A multicolor spool is no mismatch when the printer reports any one of its colors.
    service
        .add(json!({
            "color_id": BLUE_PURPLE,
            "starting_weight_grams": 1000,
            "bought_as": "refill",
            "place": ams,
            "position": 2,
        }))
        .await;
    let purple = Content {
        material: Some("PLA"),
        color: Some("#8E3FC8"),
        ..Content::default()
    };
    report(&service, H2D, (None, 2), purple).await;
    let positions: Vec<Value> = place(&places(&service).await, "H2D A")["reported"]
        .as_array()
        .expect("reported")
        .iter()
        .map(|spot| spot["position"].clone())
        .collect();
    assert_eq!(
        positions,
        [json!(1)],
        "the purple in Blue Purple is its own"
    );
}

#[tokio::test]
async fn an_ams_no_longer_reported_keeps_its_spools_and_says_why() {
    let (service, ams) = h2d().await;
    let code = spool(&service, &ams, Some(4), None).await;
    sqlx::query("update printers set status = 'unavailable', offline_since = now() where id = $1")
        .bind(H2D)
        .execute(&service.machines_pool)
        .await
        .expect("offline");
    let places_now = places(&service).await;
    let offline = place(&places_now, "H2D A");
    assert_eq!(
        (&offline["attached"], &offline["printer"]["offline"]),
        (&json!(true), &json!(true)),
        "an offline printer's AMS stays attached, and its printer says it is offline"
    );

    // The workshop keeps offline_since to show how long the outage lasted after recovery.
    sqlx::query("update printers set status = 'ready', job_state = 'printing', back_at = now() where id = $1")
        .bind(H2D)
        .execute(&service.machines_pool)
        .await
        .unwrap();
    let back = places(&service).await;
    assert_eq!(place(&back, "H2D A")["printer"]["offline"], false);
    assert_eq!(place(&back, "H2D A")["printer"]["job_state"], "printing");

    // An empty report missed before unplugging must not move stock from a detached AMS.
    let empty = observed(&service.machines_pool).await;
    sqlx::query(
        "update printer_positions set attached = false where printer_id = $1 and unit_id = 0",
    )
    .bind(H2D)
    .execute(&service.machines_pool)
    .await
    .expect("unplug");
    let slot = location(H2D, None, 4);
    append(
        &service.machines_pool,
        &[
            occupancy(slot, empty, Presence::Empty),
            occupancy(slot, empty + TimeDelta::microseconds(1), Presence::Detached),
        ],
    )
    .await;
    let places_now = places(&service).await;
    let unplugged = place(&places_now, "H2D A");
    assert_eq!(unplugged["attached"], false);
    assert_eq!(unplugged["readings"], json!([]));
    assert_eq!(unplugged["spools"][0]["code"], code);
    assert_eq!(unplugged["spools"][0]["position"], 4);
    assert_eq!(moves(&one(&service, &code).await), 0);
}

#[tokio::test]
async fn a_move_a_person_records_after_the_printer_saw_the_spool_wins() {
    let (service, _) = h2d().await;
    let rack = shelf(&service).await;
    let code = spool(&service, &rack, None, Some(TAG_A)).await;
    let seen = observed(&service.machines_pool).await;
    let (_, dryer) = service
        .post(
            "/api/filament/places",
            json!({ "name": "Dryer", "kind": "dryer" }),
        )
        .await;
    let (status, _) = service
        .send(
            Method::PUT,
            &format!("/api/filament/spools/{code}/place"),
            Some(json!({ "place": dryer["code"] })),
        )
        .await;
    assert_eq!(status, 200);

    // The durable fact arrives after the manual move, but records an earlier observation.
    report(&service, H2D, (None, 1), tagged(TAG_A)).await;
    let slot = location(H2D, None, 1);
    let loaded = || Presence::Loaded(Some(rfid(TAG_A)));
    append(&service.machines_pool, &[occupancy(slot, seen, loaded())]).await;
    let after = places(&service).await;
    let reading = &place(&after, "H2D A")["readings"][0];
    assert_eq!(reading["loaded"], true);
    assert_eq!(reading["linked_code"], code);
    assert_eq!(one(&service, &code).await["place"]["path"], "Dryer");

    // A fresh occupancy transition back to the tag is not fenced by the earlier manual move.
    let empty = observed(&service.machines_pool).await;
    append(
        &service.machines_pool,
        &[
            occupancy(slot, empty, Presence::Empty),
            occupancy(slot, empty + TimeDelta::microseconds(1), loaded()),
        ],
    )
    .await;
    assert_eq!(
        one(&service, &code).await["place"]["path"],
        "H2D A, position 1"
    );
}

#[tokio::test]
async fn a_report_is_applied_once_and_never_one_older_than_the_last() {
    let (service, _) = h2d().await;
    let rack = shelf(&service).await;
    let code = spool(&service, &rack, None, Some(TAG_A)).await;
    let other = spool(&service, &rack, None, Some(TAG_B)).await;
    report(&service, H2D, (None, 2), tagged(TAG_A)).await;
    let older = observed(&service.machines_pool).await;
    let occupied = occupancy(
        location(H2D, None, 2),
        older,
        Presence::Loaded(Some(rfid(TAG_A))),
    );
    let slot = location(H2D, None, 1);
    append(
        &service.machines_pool,
        &[
            occupied.clone(),
            occupancy(slot, older + TimeDelta::microseconds(1), Presence::Empty),
        ],
    )
    .await;
    places(&service).await;

    append(
        &service.machines_pool,
        &[
            occupied,
            occupancy(slot, older, Presence::Loaded(Some(rfid(TAG_B)))),
        ],
    )
    .await;
    let first = one(&service, &code).await;
    assert_eq!(first["place"]["path"], "H2D A, position 2");
    assert_eq!(
        moves(&first),
        1,
        "replaying the same fact does not move stock again"
    );
    let second = one(&service, &other).await;
    assert_eq!(second["place"]["path"], "Rack");
    assert_eq!(moves(&second), 0, "the newer empty observation wins");
}

#[tokio::test]
async fn two_reports_for_one_ams_spot_move_in_order_and_keep_the_newer_time() -> sqlx::Result<()> {
    let (service, ams) = h2d().await;
    let rack = shelf(&service).await;
    let number = spool(&service, &rack, None, Some(TAG_A)).await;
    let older = observed(&service.machines_pool).await;
    let newer = older + TimeDelta::microseconds(1);
    let slot = location(H2D, None, 1);
    // The latest display is empty, but neither durable transition has been consumed.
    append(
        &service.machines_pool,
        &[
            occupancy(slot, older, Presence::Loaded(Some(rfid(TAG_A)))),
            occupancy(slot, newer, Presence::Empty),
        ],
    )
    .await;

    let moved = one(&service, &number).await;
    assert!(moved["place"].is_null(), "the later report moved it out");
    assert_eq!(moves(&moved), 2, "the older report first moved it in");
    let applied: DateTime<Utc> = sqlx::query_scalar(
        "select seen_at from printer_reports_applied \
         where place_id = (select id from places where code = $1) and position = 1",
    )
    .bind(ams.as_str())
    .fetch_one(&service.pool)
    .await?;
    assert_eq!(applied, newer);
    Ok(())
}

#[tokio::test]
async fn an_ams_moved_to_another_printer_by_its_serial_keeps_recording_moves() {
    let (service, ams) = h2d().await;
    printer(&service, X1C, "X1C").await;
    let rack = shelf(&service).await;
    let tagged_spool = spool(&service, &rack, None, Some(TAG_A)).await;
    let untagged = spool(&service, &ams, Some(2), None).await;
    report(&service, H2D, (None, 1), tagged(TAG_A)).await;
    publish(
        &service,
        location(H2D, None, 1),
        Presence::Loaded(Some(rfid(TAG_A))),
    )
    .await;
    places(&service).await;
    sqlx::query("update printer_positions set attached = false where printer_id = $1")
        .bind(H2D)
        .execute(&service.machines_pool)
        .await
        .expect("unplug");

    // Plugged into the X1C, which reads the tagged spool where it was and position 2 empty.
    report(&service, X1C, (None, 1), tagged(TAG_A)).await;
    report(&service, X1C, (None, 2), Content::default()).await;
    let seen = observed(&service.machines_pool).await;
    append(
        &service.machines_pool,
        &[
            occupancy(location(H2D, None, 1), seen, Presence::Detached),
            occupancy(location(X1C, None, 2), seen, Presence::Empty),
            occupancy(
                location(X1C, None, 1),
                seen,
                Presence::Loaded(Some(rfid(TAG_A))),
            ),
        ],
    )
    .await;
    let places = places(&service).await;
    let moved = place(&places, "H2D A");
    assert_eq!(moved["code"], ams, "it keeps its code");
    assert_eq!(moved["printer"]["name"], "X1C");
    assert_eq!(moved["spools"][0]["code"], tagged_spool);
    assert_eq!(
        moves(&one(&service, &tagged_spool).await),
        1,
        "it was already there"
    );
    assert_eq!(
        last_move(&one(&service, &untagged).await),
        json!({ "from": "H2D A, position 2", "to": null, "printer": "X1C" })
    );
}

#[tokio::test]
async fn durable_reports_catch_up_without_a_wake_and_a_native_wake_applies_the_next_report() {
    // The fixture's receiver polls every two seconds. A native wake must finish
    // comfortably inside the next interval, without a request to Filament.
    const POLL: Duration = Duration::from_secs(2);
    const WAKE_DEADLINE: Duration = Duration::from_secs(1);
    const RECOVERY_DEADLINE: Duration = Duration::from_secs(10);

    let (service, ams) = h2d().await;
    let first = spool(&service, &ams, Some(3), None).await;
    let second = spool(&service, &ams, Some(2), None).await;
    let mut moved = sqlx::postgres::PgListener::connect_with(&service.pool)
        .await
        .expect("listener");
    moved.listen("filament_changes").await.expect("listen");

    publish(&service, location(H2D, None, 3), Presence::Empty).await;
    support::advance(POLL).await;
    wait_for_removal(&service, &mut moved, &first, RECOVERY_DEADLINE).await;

    publish(&service, location(H2D, None, 2), Presence::Empty).await;
    service.wake_materials();
    wait_for_removal(&service, &mut moved, &second, WAKE_DEADLINE).await;
}

async fn wait_for_removal(
    service: &Service,
    moved: &mut sqlx::postgres::PgListener,
    code: &str,
    limit: Duration,
) {
    let payload = format!("spools:{code}");
    tokio::time::timeout(limit, async {
        loop {
            if moved.recv().await.expect("Filament change").payload() == payload {
                break;
            }
        }
    })
    .await
    .expect("receiver did not commit the move");
    let place: Option<Uuid> = sqlx::query_scalar("select place_id from spools where code = $1")
        .bind(code)
        .fetch_one(&service.pool)
        .await
        .expect("spool placement");
    assert_eq!(place, None);
}

#[tokio::test]
async fn a_spool_whose_catalog_material_is_unknown_is_compared_by_color_alone() {
    let catalog = std::env::temp_dir().join(format!("prism3d-no-material-{}", Uuid::new_v4()));
    let rows = format!(
        "{}\nupdate filaments set material = null where id = 'bambu-pla-basic';",
        test_support::CATALOG_ROWS
    );
    test_support::write_catalog(&catalog, test_support::CATALOG_SCHEMA, &rows);
    let service = support::service_with(test_support::postgres().await, catalog).await;
    printer(&service, H2D, "H2D").await;
    workshop(&service, H2D).await;
    let ams = place(&places(&service).await, "H2D A")["code"].clone();
    spool(&service, &ams, Some(1), None).await;
    let reported = |color| {
        let service = &service;
        async move {
            let content = Content {
                material: Some("PLA"),
                color: Some(color),
                ..Content::default()
            };
            report(service, H2D, (None, 1), content).await;
            place(&places(service).await, "H2D A")["reported"]
                .as_array()
                .expect("reported")
                .len()
        }
    };

    assert_eq!(
        reported("#C3301F").await,
        0,
        "its own red, whatever the material"
    );
    assert_eq!(reported("#FFFFFF").await, 1, "another color still differs");
}

#[tokio::test]
async fn a_mismatch_is_judged_by_the_spools_own_values() {
    let (service, ams) = h2d().await;
    let code = spool(&service, &ams, Some(1), None).await;
    let red = Content {
        material: Some("PLA"),
        color: Some("#C3301F"),
        brand: Some("Bambu Lab"),
        product: Some("PLA Basic"),
        ..Content::default()
    };
    report(&service, H2D, (None, 1), red).await;
    assert_eq!(
        place(&places(&service).await, "H2D A")["reported"],
        json!([])
    );

    sqlx::query(
        "update spools set details_edited = '{\"color.hex\": \"#2050E0\"}' where code = $1",
    )
    .bind(&code)
    .execute(&service.pool)
    .await
    .expect("edit");
    assert_eq!(
        place(&places(&service).await, "H2D A")["reported"],
        json!([{ "position": 1, "filament": "Red PLA" }]),
        "the color edited on the spool is not the one the printer reports"
    );
}
