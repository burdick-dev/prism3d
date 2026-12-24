//! AMS units and external holders as places (ADR 0019). The Machines rows seed the current
//! snapshot and placement revisions, not the durable occupancy feed.

use crate::support;

use reqwest::Method;
use serde_json::Value;
use serde_json::json;
use support::BASIC_RED;
use support::OwnerDatabase;
use support::Service;
use support::service;
use support::service_on;
use uuid::Uuid;

const H2D: Uuid = Uuid::from_u128(1);
const X1C: Uuid = Uuid::from_u128(2);
const CORE_ONE: Uuid = Uuid::from_u128(3);

async fn printer(service: &Service, id: Uuid, name: &str, model: &str) {
    sqlx::query("insert into printers (id, name, model) values ($1, $2, $3)")
        .bind(id)
        .bind(name)
        .bind(model)
        .execute(&service.machines_pool)
        .await
        .expect("printer");
}

async fn remove_printer(service: &Service, printer: Uuid) {
    sqlx::query("delete from printers where id = $1")
        .bind(printer)
        .execute(&service.machines_pool)
        .await
        .expect("remove printer");
}

/// The rows the printer service writes for one AMS unit with `count` positions, all empty.
async fn ams(service: &Service, printer: Uuid, unit: i32, serial: Option<&str>, count: i32) {
    for position in 1..=count {
        sqlx::query(
            "insert into printer_positions (printer_id, holder, unit_id, unit_serial, unit_model, \
             position) values ($1, 'ams:' || $2, $2, $3, 'AMS 2 Pro', $4)",
        )
        .bind(printer)
        .bind(unit)
        .bind(serial)
        .bind(position)
        .execute(&service.machines_pool)
        .await
        .expect("ams position");
    }
}

async fn external(service: &Service, printer: Uuid, holder: &str, label: &str) {
    sqlx::query(
        "insert into printer_positions (printer_id, holder, label, position) values ($1, $2, $3, 1)",
    )
    .bind(printer)
    .bind(holder)
    .bind(label)
    .execute(&service.machines_pool)
    .await
    .expect("external holder");
}

/// What the printer service writes when a unit stops being reported while its printer answers.
async fn unplug(service: &Service, printer: Uuid, unit: i32) {
    sqlx::query(
        "update printer_positions set attached = false where printer_id = $1 and unit_id = $2",
    )
    .bind(printer)
    .bind(unit)
    .execute(&service.machines_pool)
    .await
    .expect("unplug");
}

async fn places(service: &Service) -> Vec<Value> {
    service.get("/api/filament/places").await["places"]
        .as_array()
        .expect("places")
        .clone()
}

fn named<'a>(places: &'a [Value], name: &str) -> &'a Value {
    places
        .iter()
        .find(|place| place["name"] == name)
        .unwrap_or_else(|| panic!("no place named {name} in {places:?}"))
}

fn names(places: &[Value], kind: &str) -> Vec<String> {
    places
        .iter()
        .filter(|place| place["kind"] == kind)
        .map(|place| place["name"].as_str().expect("name").to_string())
        .collect()
}

async fn spool_in(service: &Service, place: &Value, position: Option<i32>) -> String {
    service
        .add(json!({
            "color_id": BASIC_RED,
            "starting_weight_grams": 1000,
            "bought_as": "refill",
            "place": place["code"],
            "position": position,
        }))
        .await
}

async fn move_to(service: &Service, code: &str, to: Value) -> (u16, Value) {
    service
        .send(
            Method::PUT,
            &format!("/api/filament/spools/{code}/place"),
            Some(to),
        )
        .await
}

async fn move_reviewed(service: &Service, code: &str, to: Value, review: &str) -> (u16, Value) {
    service
        .send_reviewed(
            Method::PUT,
            &format!("/api/filament/spools/{code}/place"),
            Some(to),
            Some(review),
        )
        .await
}

fn slot_review(slot: &Value) -> &str {
    slot["placement_review"].as_str().expect("slot review")
}

#[tokio::test]
async fn a_printer_that_reports_ams_positions_and_no_holder_has_no_external_holder() {
    let service = service().await;
    printer(&service, H2D, "H3C", "H2C").await;
    printer(&service, CORE_ONE, "Core One", "Core One").await;
    ams(&service, H2D, 32, Some("19C06A510600456"), 9).await;

    let places = places(&service).await;
    assert_eq!(names(&places, "ams"), ["H3C A"]);
    assert_eq!(
        names(&places, "external"),
        ["Core One External"],
        "only the printer that reports nothing has the generic holder"
    );
}

#[tokio::test]
async fn each_ams_and_external_holder_a_printer_reports_is_a_place() {
    let service = service().await;
    printer(&service, H2D, "H2D", "H2D").await;
    printer(&service, CORE_ONE, "Core One", "Core One").await;
    ams(&service, H2D, 0, Some("19C06A510600123"), 4).await;
    ams(&service, H2D, 1, None, 4).await;
    external(&service, H2D, "external:255", "External right").await;
    external(&service, H2D, "external:254", "External left").await;

    let places = places(&service).await;
    assert_eq!(names(&places, "ams"), ["H2D A", "H2D B"]);
    assert_eq!(
        names(&places, "external"),
        [
            "Core One External",
            "H2D External left",
            "H2D External right"
        ],
        "a printer that reports no holder has one External holder"
    );
    let first = named(&places, "H2D A");
    assert_eq!(
        (
            &first["unit_model"],
            &first["positions"],
            &first["attached"]
        ),
        (&json!("AMS 2 Pro"), &json!(4), &json!(true))
    );
    assert_eq!(first["printer"]["name"], "H2D");
    assert_eq!(
        named(&places, "H2D External left")["label"],
        "External left"
    );
}

#[tokio::test]
async fn an_ams_with_a_serial_moves_to_another_printer_with_its_spools_and_its_name() {
    let service = service().await;
    printer(&service, H2D, "H2D", "H2D").await;
    printer(&service, X1C, "X1C", "X1 Carbon").await;
    ams(&service, X1C, 0, Some("OTHER"), 4).await;
    ams(&service, H2D, 0, Some("19C06A510600123"), 4).await;
    let before = places(&service).await;
    let code = spool_in(&service, named(&before, "H2D A"), Some(3)).await;
    let path = format!("/api/filament/spools/{code}");
    assert_eq!(
        service.get(&path).await["place"]["path"],
        "H2D A, position 3"
    );

    unplug(&service, H2D, 0).await;
    let unplugged = places(&service).await;
    let detached = named(&unplugged, "H2D A");
    assert_eq!(detached["attached"], false);
    assert_eq!(
        detached["printer"]["name"], "H2D",
        "a detached AMS names the printer it was last on"
    );
    assert_eq!(detached["spools"][0]["code"], code);

    ams(&service, X1C, 1, Some("19C06A510600123"), 4).await;
    // The X1C reports the spool, without a tag, where it was.
    sqlx::query(
        "update printer_positions set loaded = true, material = 'PLA' \
         where printer_id = $1 and holder = 'ams:1' and position = 3",
    )
    .bind(X1C)
    .execute(&service.machines_pool)
    .await
    .expect("loaded");
    let moved = places(&service).await;
    assert_eq!(names(&moved, "ams"), ["H2D A", "X1C A"]);
    let ams = named(&moved, "H2D A");
    assert_eq!(
        (&ams["attached"], &ams["printer"]["name"]),
        (&json!(true), &json!("X1C"))
    );
    assert_eq!(
        ams["spools"][0]["position"], 3,
        "its spools stay where they were in it"
    );
}

#[tokio::test]
async fn an_ams_without_a_serial_is_its_printers_unit_and_a_new_name_is_unique() {
    let service = service().await;
    printer(&service, H2D, "H2D", "H2D").await;
    printer(&service, X1C, "X1C", "X1 Carbon").await;
    // A place someone named before the AMS was reported.
    let (status, _) = service
        .post(
            "/api/filament/places",
            json!({ "name": "X1C A", "kind": "dryer" }),
        )
        .await;
    assert_eq!(status, 201);
    ams(&service, H2D, 0, None, 4).await;
    ams(&service, X1C, 0, None, 4).await;
    places(&service).await;
    let places = places(&service).await;
    assert_eq!(
        names(&places, "ams"),
        ["H2D A", "X1C A 2"],
        "each printer's unit 0 is its own AMS, added once, named apart from every place"
    );
}

#[tokio::test]
async fn a_spool_moves_into_an_ams_position_or_onto_a_holder_and_keeps_its_home() {
    let service = service().await;
    printer(&service, H2D, "H2D", "H2D").await;
    ams(&service, H2D, 0, None, 4).await;
    external(&service, H2D, "external:255", "External right").await;
    let (_, shelf) = service
        .post(
            "/api/filament/places",
            json!({ "name": "Rack", "kind": "shelf", "rows": 2 }),
        )
        .await;
    let places = places(&service).await;
    let ams = named(&places, "H2D A")["code"].clone();
    let holder = named(&places, "H2D External right")["code"].clone();
    let code = service
        .add(json!({
            "color_id": BASIC_RED,
            "starting_weight_grams": 1000,
            "bought_as": "refill",
            "place": shelf["code"],
        }))
        .await;
    move_to(&service, &code, json!({ "place": shelf["code"], "row": 2 })).await;

    for (to, why) in [
        (
            json!({ "place": ams, "position": 5 }),
            "past the last position",
        ),
        (
            json!({ "place": holder, "position": 1 }),
            "a position on a holder",
        ),
        (json!({ "place": ams, "row": 1 }), "a row in an AMS"),
        (
            json!({ "place": shelf["code"], "position": 1 }),
            "a position on a shelf",
        ),
    ] {
        let (status, body) = move_to(&service, &code, to).await;
        assert_eq!(status, 422, "{why}: {body}");
    }

    let (status, spool) = move_to(&service, &code, json!({ "place": ams, "position": 3 })).await;
    assert_eq!(status, 200, "{spool}");
    let path = format!("/api/filament/spools/{code}");
    let spool = service.get(&path).await;
    assert_eq!(spool["place"]["path"], "H2D A, position 3");
    assert_eq!(spool["place"]["position"], 3);
    assert_eq!(spool["home"]["path"], "Rack, row 2", "an AMS is not a home");
    let (status, _) = move_to(&service, &code, json!({ "place": holder })).await;
    assert_eq!(status, 200);
    let spool = service.get(&path).await;
    assert_eq!(spool["place"]["path"], "H2D External right");
    let last = spool["history"]
        .as_array()
        .expect("history")
        .last()
        .cloned();
    assert_eq!(
        last.expect("moved")["detail"],
        json!({ "from": "H2D A, position 3", "to": "H2D External right" })
    );
    let counts = service.get("/api/filament/spools").await["counts"].clone();
    assert_eq!(counts["in_printers"], 1);
}

#[tokio::test]
async fn an_ams_is_renamed_but_not_reshaped_and_a_holder_is_not_renamed() {
    let service = service().await;
    printer(&service, H2D, "H2D", "H2D").await;
    ams(&service, H2D, 0, None, 4).await;
    external(&service, H2D, "external:255", "External right").await;
    let places = places(&service).await;
    let ams = format!(
        "/api/filament/places/{}",
        named(&places, "H2D A")["code"].as_str().unwrap()
    );
    let holder = format!(
        "/api/filament/places/{}",
        named(&places, "H2D External right")["code"]
            .as_str()
            .unwrap()
    );

    let (status, body) = service
        .send(
            Method::PATCH,
            &ams,
            Some(json!({ "name": "Left AMS", "rows": 2 })),
        )
        .await;
    assert_eq!(status, 422, "{body}");
    let (status, body) = service
        .send(Method::PATCH, &ams, Some(json!({ "name": "Left AMS" })))
        .await;
    assert_eq!(status, 200, "{body}");
    let (status, _) = service
        .send(Method::PATCH, &holder, Some(json!({ "name": "Mine" })))
        .await;
    assert_eq!(status, 409);
    let (status, _) = service.send(Method::DELETE, &ams, None).await;
    assert_eq!(status, 409, "an AMS a printer reports would come back");

    let places = self::places(&service).await;
    assert_eq!(
        names(&places, "ams"),
        ["Left AMS"],
        "the next sync keeps its name"
    );
    unplug(&service, H2D, 0).await;
    let detached = self::places(&service).await;
    assert_eq!(named(&detached, "Left AMS")["attached"], false);
    let (status, body) = service.send(Method::DELETE, &ams, None).await;
    assert_eq!(status, 204, "an empty detached AMS can go: {body}");
    assert_eq!(
        names(&self::places(&service).await, "ams"),
        Vec::<String>::new()
    );
}

#[tokio::test]
async fn a_slot_names_its_ams_and_position_for_the_printer_card() {
    let service = service().await;
    printer(&service, H2D, "H2D", "H2D").await;
    ams(&service, H2D, 0, Some("19C06A510600123"), 4).await;
    external(&service, H2D, "external:254", "External left").await;
    let slot = service
        .get(&format!(
            "/api/filament/printer-slot?printer={H2D}&unit_id=0&slot=3"
        ))
        .await;
    assert_eq!(
        (&slot["place"]["name"], &slot["place"]["position"]),
        (&json!("H2D A"), &json!(3))
    );
    let slot = service
        .get(&format!(
            "/api/filament/printer-slot?printer={H2D}&holder=external:254"
        ))
        .await;
    assert_eq!(slot["place"]["name"], "H2D External left");
}

#[tokio::test]
async fn a_manual_assignment_follows_the_active_holder_not_a_removed_printers_name() {
    let service = service().await;
    let old = Uuid::new_v4();
    printer(&service, old, "CoreOne L", "prusa-core-one-l").await;
    let previous = places(&service).await;
    let former = named(&previous, "CoreOne L External");
    let code = spool_in(&service, former, None).await;
    remove_printer(&service, old).await;

    printer(&service, CORE_ONE, "Core One L", "prusa-core-one-l").await;
    let url = format!("/api/filament/printer-slot?printer={CORE_ONE}&holder=external");
    let slot = service.get(&url).await;
    assert_eq!(
        slot["placed"],
        Value::Null,
        "similar names are not hardware evidence"
    );
    let target = &slot["place"]["code"];
    assert_ne!(target, &former["code"]);
    let listed = places(&service).await;
    assert_eq!(named(&listed, "Core One L External")["attached"], true);
    assert_eq!(named(&listed, "CoreOne L External")["attached"], false);
    let removed = service
        .get(&format!(
            "/api/filament/printer-slot?printer={old}&holder=external"
        ))
        .await;
    assert_eq!(removed["place"], Value::Null);

    let to = json!({"place":target, "expected":{
        "place":target, "occupants":[], "from_place":former["code"]
    }});
    let (status, moved) = move_reviewed(&service, &code, to, slot_review(&slot)).await;
    assert_eq!(status, 200, "{moved}");
    assert_eq!(moved["place"]["code"], *target);
    let slot = service.get(&url).await;
    assert_eq!(slot["placed"]["code"], code);
    assert_eq!(slot["placed"]["material"], "PLA");
    assert_eq!(slot["placed"]["color_name"], "Red");
    assert_eq!(slot["placed"]["remaining_weight_grams"], 1000.0);
    assert_eq!(slot["spool"], Value::Null, "it has no RFID report");
    assert_eq!(
        names(&places(&service).await, "external"),
        ["Core One L External"]
    );

    let (status, _) = move_to(&service, &code, json!({"place":former["code"]})).await;
    assert_eq!(status, 409, "a removed printer is not a move destination");
    assert_eq!(service.get(&url).await["placed"]["code"], code);
    let (status, _) = move_to(&service, &code, json!({"place":null})).await;
    assert_eq!(status, 200);
    assert_eq!(service.get(&url).await["placed"], Value::Null);
}

#[tokio::test]
async fn a_saved_move_from_an_old_holder_cannot_take_a_spool_already_moved_elsewhere() {
    let service = service().await;
    printer(&service, CORE_ONE, "Core One", "prusa-core-one").await;
    printer(&service, X1C, "Spare", "other").await;
    let listed = places(&service).await;
    let old = named(&listed, "Spare External");
    let code = spool_in(&service, old, None).await;
    remove_printer(&service, X1C).await;
    let url = format!("/api/filament/printer-slot?printer={CORE_ONE}");
    let slot = service.get(&url).await;
    let target = &slot["place"]["code"];
    let (status, _) = move_to(&service, &code, json!({"place":null})).await;
    assert_eq!(status, 200);
    let to = json!({"place":target,"expected":{
        "place":target,"occupants":[],"from_place":old["code"]
    }});
    let (status, answer) = move_reviewed(&service, &code, to, slot_review(&slot)).await;
    assert_eq!(status, 409, "{answer}");
    assert_eq!(service.get(&url).await["placed"], Value::Null);
    let spool = service.get(&format!("/api/filament/spools/{code}")).await;
    assert_eq!(spool["place"], Value::Null, "the concurrent move stands");
}

#[tokio::test]
async fn a_holders_first_sensor_reading_blocks_a_pending_manual_transfer() {
    let service = service().await;
    printer(&service, CORE_ONE, "Core One", "prusa-core-one").await;
    printer(&service, X1C, "Spare", "other").await;
    let listed = places(&service).await;
    let old = named(&listed, "Spare External");
    let code = spool_in(&service, old, None).await;
    remove_printer(&service, X1C).await;

    let url = format!("/api/filament/printer-slot?printer={CORE_ONE}");
    let slot = service.get(&url).await;
    let target = &slot["place"]["code"];
    let review = slot_review(&slot);
    // The first report uses the existing fallback's key: the place code alone is unchanged.
    external(&service, CORE_ONE, "external", "External").await;
    let to = json!({"place": target, "expected": {
        "place": target, "occupants": [], "from_place": old["code"]
    }});
    let (status, answer) = move_reviewed(&service, &code, to, review).await;
    assert_eq!(status, 409, "{answer}");
    assert_eq!(answer["code"], "stale_placement_review");
    let after = places(&service).await;
    assert_eq!(named(&after, "Spare External")["spools"][0]["code"], code);
    let holder = named(&after, "Core One External");
    assert_eq!(holder["code"], *target);
    assert_eq!(holder["readings"][0]["loaded"], false);
    assert_eq!(holder["spools"], json!([]));
}

#[tokio::test]
async fn a_slot_without_a_tag_names_the_spool_a_person_put_in_its_place() {
    let service = service().await;
    service.reads(H2D, "external:255", 1, None).await;
    let url = format!("/api/filament/printer-slot?printer={H2D}&holder=external:255");
    let slot = service.get(&url).await;
    assert_eq!(slot["placed"], Value::Null, "nothing is there yet");

    let code = service
        .add(json!({ "color_id": BASIC_RED, "starting_weight_grams": 1000, "bought_as": "spool" }))
        .await;
    let (status, moved) = move_reviewed(
        &service,
        &code,
        json!({ "place": slot["place"]["code"] }),
        slot_review(&slot),
    )
    .await;
    assert_eq!(status, 200, "{moved}");
    let slot = service.get(&url).await;
    assert_eq!(slot["placed"]["code"], json!(code));
    assert_eq!(slot["placed"]["material"], "PLA");
    assert_eq!(slot["placed"]["hex"], "#C12E1F");
    assert_eq!(slot["spool"], Value::Null, "no tag found it");
}

#[tokio::test]
async fn a_spool_put_in_a_slot_takes_the_place_of_the_one_there() {
    let service = service().await;
    printer(&service, H2D, "H2D", "H2D").await;
    external(&service, H2D, "external:254", "External left").await;
    let url = format!("/api/filament/printer-slot?printer={H2D}&holder=external:254");
    let holder = service.get(&url).await["place"]["code"].clone();
    let first = service
        .add(json!({ "color_id": BASIC_RED, "starting_weight_grams": 1000, "bought_as": "spool" }))
        .await;
    let second = service
        .add(json!({ "color_id": BASIC_RED, "starting_weight_grams": 1000, "bought_as": "spool" }))
        .await;
    for code in [&first, &second] {
        let (status, moved) = move_to(&service, code, json!({ "place": holder })).await;
        assert_eq!(status, 200, "{moved}");
    }
    let slot = service.get(&url).await;
    assert_eq!(slot["placed"]["code"], json!(second));
    let left = service.get(&format!("/api/filament/spools/{first}")).await;
    assert_eq!(left["place"], Value::Null, "the one before is not placed");
    assert_eq!(left["history"].as_array().expect("history").len(), 3);
}

#[tokio::test]
async fn two_spools_put_in_one_slot_at_once_leave_one_there() {
    let service = service().await;
    printer(&service, H2D, "H2D", "H2D").await;
    external(&service, H2D, "external:254", "External left").await;
    let url = format!("/api/filament/printer-slot?printer={H2D}&holder=external:254");
    let holder = service.get(&url).await["place"]["code"].clone();
    let add = || {
        service.add(
            json!({ "color_id": BASIC_RED, "starting_weight_grams": 1000, "bought_as": "spool" }),
        )
    };
    let (first, second) = (add().await, add().await);
    let to = json!({ "place": holder });
    let ((one, _), (two, _)) = tokio::join!(
        move_to(&service, &first, to.clone()),
        move_to(&service, &second, to.clone())
    );
    assert_eq!((one, two), (200, 200));
    let slot = service.get(&url).await;
    let in_slot = [&first, &second]
        .into_iter()
        .filter(|code| slot["placed"]["code"] == json!(code))
        .count();
    assert_eq!(in_slot, 1);
    let listed = places(&service).await;
    let held = named(&listed, "H2D External left")["spools"]
        .as_array()
        .expect("spools")
        .len();
    assert_eq!(held, 1, "only one spool is in the holder");
}

#[tokio::test]
async fn an_external_holder_stays_visible_with_its_spools_until_they_are_moved() {
    let database = OwnerDatabase::fresh().await;
    database.pool.migrate().await.expect("inventory baseline");
    let place = Uuid::from_u128(10);
    crate::owner_sql!(
        &database.pool,
        sqlx::query(
            "insert into places (id, kind, name, printer_id, holder, label, code)
             values ($1, 'external', 'H2D', $2, 'external', 'External', 'EX7')"
        )
        .bind(place)
        .bind(H2D),
        execute
    )
    .expect("legacy external holder");
    crate::owner_sql!(
        &database.pool,
        sqlx::query(
            "insert into spools (id, place_id, remaining_weight_grams, starting_weight_grams,
             catalog_id, bought_as, code) values ($1, $2, 800, 1000, $3, 'refill', 'ST7K2')"
        )
        .bind(Uuid::new_v4())
        .bind(place)
        .bind(Uuid::parse_str(BASIC_RED).unwrap()),
        execute
    )
    .expect("retained stock");
    let service = service_on(database).await;
    printer(&service, H2D, "H2D", "H2D").await;
    external(&service, H2D, "external:255", "External right").await;

    let places = places(&service).await;
    let holder = named(&places, "H2D External");
    let code: String = crate::owner_sql!(
        &service.pool,
        sqlx::query_scalar("select code from places where id = $1").bind(place),
        fetch_one
    )
    .expect("code");
    assert_eq!(holder["code"], code.as_str(), "it is the same place");
    assert_eq!(holder["kind"], "external");
    assert_eq!(
        holder["spools"].as_array().map(Vec::len),
        Some(1),
        "it keeps its spools, and is shown while it holds them"
    );
    assert_eq!(
        names(&places, "external"),
        ["H2D External", "H2D External right"]
    );
}
