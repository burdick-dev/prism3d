//! RFID tags linked from a printer's slot (#123 step 7, #12): a tag is linked only while the
//! printer reads it in that slot, to a new spool or to one of yours without an RFID tag; the slots
//! whose tag no spool has and the spools without a tag are listed for picking; and an RFID tag
//! can be removed, keeping its history.

use crate::support;

use reqwest::Method;
use serde_json::Value;
use serde_json::json;
use support::BASIC_RED;
use support::Service;
use support::kinds;
use support::service;
use uuid::Uuid;

const H2D: Uuid = Uuid::from_u128(1);
const TAG: &str = "A1B2C3D4E5F60718293A4B5C6D7E8F90";
const OTHER: &str = "0718293A4B5C6D7E8F90A1B2C3D4E5F6";
/// A tag no spool has.
const FRESH: &str = "F0E1D2C3B4A5968778695A4B3C2D1E0F";
const STALE_REVIEW: &str = "stale_placement_review";
const JADE_WHITE: &str = "0f6c2f6e-0001-4000-8000-000000000002";

/// The tag as read in position `slot` of the H2D's AMS unit 0.
fn in_ams(tag: &str, slot: i32) -> Value {
    json!({ "kind": "bambu_rfid", "value": tag, "printer": H2D, "unit_id": 0, "slot": slot })
}

async fn spool(service: &Service, color: &str) -> String {
    service
        .add(json!({ "color_id": color, "starting_weight_grams": 1000, "bought_as": "spool" }))
        .await
}

fn new_spool(tag: Value) -> Value {
    json!({
        "color_id": BASIC_RED,
        "starting_weight_grams": 1000,
        "bought_as": "spool",
        "rfid_tag": tag,
    })
}

async fn count(service: &Service) -> i64 {
    crate::owner_sql!(
        &service.pool,
        sqlx::query_scalar("select count(*) from spools"),
        fetch_one
    )
    .expect("count")
}

async fn review_tag_slot(service: &Service, tag: &Value) -> Option<String> {
    let printer = tag["printer"].as_str()?.parse().expect("printer ID");
    match tag["unit_id"].as_i64() {
        Some(unit) => {
            let slot = i32::try_from(tag["slot"].as_i64()?).expect("slot");
            service
                .slot_review(printer, &format!("ams:{unit}"), slot)
                .await
        }
        None => {
            let holder = tag["holder"].as_str().unwrap_or("external");
            service.slot_review(printer, holder, 1).await
        }
    }
}

async fn add_from_tag(service: &Service, tag: Value) -> String {
    let review = review_tag_slot(service, &tag).await;
    service
        .add_reviewed(new_spool(tag), review.as_deref())
        .await
}

async fn link(service: &Service, code: &str, tag: Value) -> (u16, Value) {
    let review = review_tag_slot(service, &tag).await;
    service
        .send_reviewed(
            Method::POST,
            &format!("/api/filament/spools/{code}/rfid-tag"),
            Some(tag),
            review.as_deref(),
        )
        .await
}

fn codes(answer: &Value, list: &str) -> Vec<Value> {
    answer[list]
        .as_array()
        .expect("list")
        .iter()
        .map(|item| item["code"].clone())
        .collect()
}

#[tokio::test]
async fn standalone_refuses_to_add_or_link_a_spool_by_printer_rfid() {
    let service = support::standalone().await;
    let form = new_spool(in_ams(TAG, 3));
    let (status, answer) = service.post("/api/filament/spools", form).await;
    assert_eq!(status, 422, "{answer}");
    assert_eq!(count(&service).await, 0);
    assert_eq!(
        service.get("/api/filament/places").await["places"],
        json!([])
    );

    let code = spool(&service, BASIC_RED).await;
    let path = format!("/api/filament/spools/{code}");
    let before = service.get(&path).await;
    assert_eq!(before["tags"], json!([]));
    let (status, answer) = link(&service, &code, in_ams(TAG, 3)).await;
    assert_eq!(status, 404, "{answer}");
    assert_eq!(service.get(&path).await, before);
}

#[tokio::test]
async fn a_new_spool_takes_a_tag_only_while_the_printer_reads_it_in_that_slot() {
    let service = service().await;
    service.reads(H2D, "ams:0", 3, Some(TAG)).await;
    service.reads(H2D, "ams:0", 4, None).await;
    service.reads(H2D, "external:255", 1, Some(OTHER)).await;
    let refused = [
        in_ams(TAG, 2),
        in_ams(TAG, 4),
        in_ams(OTHER, 3),
        json!({ "kind": "bambu_rfid", "value": TAG, "printer": Uuid::from_u128(7), "unit_id": 0, "slot": 3 }),
        json!({ "kind": "bambu_rfid", "value": OTHER, "printer": H2D }),
    ];
    for tag in refused {
        let review = review_tag_slot(&service, &tag).await;
        let (status, answer) = service
            .send_reviewed(
                Method::POST,
                "/api/filament/spools",
                Some(new_spool(tag)),
                review.as_deref(),
            )
            .await;
        assert_eq!(status, 409, "{answer}");
        assert_eq!(answer["code"], STALE_REVIEW);
    }
    assert_eq!(count(&service).await, 0, "a refused tag adds no spool");

    let ams = add_from_tag(&service, in_ams(&TAG.to_ascii_lowercase(), 3)).await;
    let on_holder =
        json!({ "kind": "bambu_rfid", "value": OTHER, "printer": H2D, "holder": "external:255" });
    let holder = add_from_tag(&service, on_holder).await;
    let page = service.get(&format!("/api/filament/spools/{ams}")).await;
    assert_eq!(page["place"]["path"], "H2D A, position 3");
    let page = service.get(&format!("/api/filament/spools/{holder}")).await;
    assert_eq!(page["place"]["path"], "H2D External right");

    // An AMS unplugged keeps what it last read, but no longer reads it.
    let review = service
        .slot_review(H2D, "ams:0", 3)
        .await
        .expect("attached slot");
    sqlx::query("update printer_positions set attached = false, tag = $1 where position = 3")
        .bind(FRESH)
        .execute(&service.machines_pool)
        .await
        .expect("unplugged");
    let (status, answer) = service
        .send_reviewed(
            Method::POST,
            "/api/filament/spools",
            Some(new_spool(in_ams(FRESH, 3))),
            Some(&review),
        )
        .await;
    assert_eq!(status, 409, "{answer}");
    assert_eq!(answer["code"], STALE_REVIEW);
}

#[tokio::test]
async fn linking_a_tag_places_the_spool_even_after_the_report_was_processed() {
    let service = service().await;
    let (_, rack) = service
        .post(
            "/api/filament/places",
            json!({"kind":"shelf","name":"Rack"}),
        )
        .await;
    let code = service.add(json!({
        "color_id": BASIC_RED, "starting_weight_grams": 1000, "bought_as": "spool", "place":rack["code"]
    })).await;
    service.report_tag(H2D, "ams:0", 3, TAG).await;
    let places = service.get("/api/filament/places").await;
    let ams = places["places"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["kind"] == "ams")
        .unwrap();
    assert_eq!(ams["reported"][0]["rfid_tag"], in_ams(TAG, 3));
    let review = service.slot_review(H2D, "ams:0", 3).await;
    let prior = service
        .add_reviewed(
            json!({
                "color_id": JADE_WHITE, "starting_weight_grams": 1000, "bought_as":"spool",
                "place": ams["code"], "position": 3
            }),
            review.as_deref(),
        )
        .await;

    let mut tag = in_ams(TAG, 3);
    let unlinked = service.get("/api/filament/rfid-tags/unlinked").await;
    assert_eq!(unlinked["slots"][0]["placed"], prior);
    tag["expected"] = json!({ "place": ams["code"], "occupants": [] });
    let (status, refused) = link(&service, &code, tag.clone()).await;
    assert_eq!(status, 409, "{refused}");
    tag["expected"]["occupants"] = json!([prior]);
    let (status, linked) = link(&service, &code, tag).await;
    assert_eq!(status, 200, "{linked}");

    assert_eq!(linked["place"]["path"], "H2D A, position 3");
    assert_eq!(linked["home"]["path"], "Rack");
    let places = service.get("/api/filament/places").await;
    assert_eq!(codes(&places, "not_placed"), [json!(prior)]);
    assert_eq!(
        places["not_placed"][0]["taken_out"]["from"],
        "H2D A, position 3"
    );

    // A new session can record the same physical spool again.
    service.report_tag(H2D, "ams:0", 3, TAG).await;
    let page = service.get(&format!("/api/filament/spools/{code}")).await;
    assert_eq!(page["place"]["name"], "H2D A", "{page}");
    assert_eq!(page["place"]["position"], 3);
    assert_eq!(kinds(&page), ["added", "tag_added", "moved"]);
}

#[tokio::test]
async fn a_changed_tag_sends_the_old_spool_to_holding_without_guessing_its_replacement() {
    let service = service().await;
    service.report_tag(H2D, "external:255", 1, TAG).await;
    let tag = |value: &str| {
        json!({
            "kind":"bambu_rfid", "value":value, "printer":H2D, "holder":"external:255"
        })
    };
    let old = add_from_tag(&service, tag(TAG)).await;
    service.report_tag(H2D, "external:255", 1, OTHER).await;
    let places = service.get("/api/filament/places").await;
    assert_eq!(codes(&places, "not_placed"), [json!(old)]);
    let holder = &places["places"][0];
    assert_eq!(holder["reported"][0]["rfid_tag"], tag(OTHER));
    assert_eq!(holder["spools"], json!([]));

    let (status, linked) = link(&service, &old, tag(OTHER)).await;
    assert_eq!(status, 409, "{linked}");
    let next = spool(&service, BASIC_RED).await;
    let (status, linked) = link(&service, &next, tag(OTHER)).await;
    assert_eq!(status, 200, "{linked}");
    assert_eq!(linked["place"]["path"], "H2D External right");
}

#[tokio::test]
async fn a_tag_without_filament_details_is_still_available_to_link() {
    let service = service().await;
    service.reads(H2D, "ams:0", 1, Some(TAG)).await;
    service.reads(H2D, "ams:0", 2, None).await;
    sqlx::query("update printer_positions set material = null, color = null, product = null")
        .execute(&service.machines_pool)
        .await
        .unwrap();
    let places = service.get("/api/filament/places").await;
    assert_eq!(
        places["places"][0]["reported"],
        json!([{
            "position": 1, "filament": "an unknown RFID tag", "rfid_tag": in_ams(TAG, 1)
        }]),
        "a loaded slot without either a tag or a description has nothing to report"
    );
}

#[tokio::test]
async fn a_confirmed_move_cannot_displace_a_spool_the_person_did_not_see() {
    let service = service().await;
    service.reads(H2D, "ams:0", 3, None).await;
    let places = service.get("/api/filament/places").await;
    let ams = &places["places"][0];
    let review = ams["placement_reviews"][0]["token"]
        .as_str()
        .expect("review");
    let code = &ams["code"];
    let seen_at = &ams["readings"][0]["seen_at"];
    let first = spool(&service, BASIC_RED).await;
    let second = spool(&service, JADE_WHITE).await;
    let to = json!({
        "place": code, "position": 3,
        "expected": { "place": code, "occupants": [], "seen_at": seen_at }
    });
    for (code, expected) in [(&first, 200), (&second, 409)] {
        let (status, answer) = service
            .send_reviewed(
                Method::PUT,
                &format!("/api/filament/spools/{code}/place"),
                Some(to.clone()),
                Some(review),
            )
            .await;
        assert_eq!(status, expected, "{answer}");
    }
    let places = service.get("/api/filament/places").await;
    assert_eq!(codes(&places["places"][0], "spools"), [json!(first)]);
    assert_eq!(codes(&places, "not_placed"), [json!(second)]);
}

#[tokio::test]
async fn linking_the_current_occupant_resolves_legacy_duplicate_placements() {
    let service = service().await;
    service.reads(H2D, "ams:0", 3, Some(TAG)).await;
    let places = service.get("/api/filament/places").await;
    let ams = &places["places"][0]["code"];
    let first = spool(&service, BASIC_RED).await;
    let second = spool(&service, JADE_WHITE).await;
    crate::owner_sql!(
        &service.pool,
        sqlx::query(
            "update spools set place_id = (select id from places where code=$1), position=3"
        )
        .bind(ams.as_str()),
        execute
    )
    .unwrap();
    let (status, linked) = link(&service, &first, in_ams(TAG, 3)).await;
    assert_eq!(status, 200, "{linked}");
    assert_eq!(kinds(&linked), ["added", "tag_added"]);
    let places = service.get("/api/filament/places").await;
    assert_eq!(codes(&places["places"][0], "spools"), [json!(first)]);
    assert_eq!(codes(&places, "not_placed"), [json!(second)]);
    assert_eq!(places["places"][0]["spools"][0]["has_rfid"], true);
}

#[tokio::test]
async fn adding_from_a_slot_displaces_only_on_a_valid_single_spool_add() {
    let service = service().await;
    service.reads(H2D, "ams:0", 3, Some(TAG)).await;
    let places = service.get("/api/filament/places").await;
    let ams = &places["places"][0]["code"];
    let mut form = json!({
        "color_id": BASIC_RED, "starting_weight_grams":1000, "bought_as":"spool",
        "place":ams, "position":3
    });
    let review = service.slot_review(H2D, "ams:0", 3).await;
    let first = service.add_reviewed(form.clone(), review.as_deref()).await;
    form["count"] = json!(2);
    let review = service.slot_review(H2D, "ams:0", 3).await;
    let (status, _) = service
        .send_reviewed(
            Method::POST,
            "/api/filament/spools",
            Some(form.clone()),
            review.as_deref(),
        )
        .await;
    assert_eq!(status, 422);
    form["count"] = json!(1);
    form["rfid_tag"] = in_ams(TAG, 3);
    form["position"] = json!(2);
    let review = service.slot_review(H2D, "ams:0", 3).await;
    let (status, _) = service
        .send_reviewed(
            Method::POST,
            "/api/filament/spools",
            Some(form.clone()),
            review.as_deref(),
        )
        .await;
    assert_eq!(status, 409);
    assert_eq!(count(&service).await, 1);
    form["position"] = json!(3);
    let review = service.slot_review(H2D, "ams:0", 3).await;
    let second = service.add_reviewed(form, review.as_deref()).await;
    let places = service.get("/api/filament/places").await;
    assert_eq!(codes(&places, "not_placed"), [json!(first)]);
    assert_eq!(codes(&places["places"][0], "spools"), [json!(second)]);
}

#[tokio::test]
async fn your_spools_without_an_rfid_tag_are_listed_for_a_slot() {
    let service = service().await;
    service.reads(H2D, "ams:0", 1, Some(TAG)).await;
    let tagged = add_from_tag(&service, in_ams(TAG, 1)).await;
    let red = spool(&service, BASIC_RED).await;
    let white = spool(&service, JADE_WHITE).await;
    let used_up = spool(&service, BASIC_RED).await;
    service
        .post(
            &format!("/api/filament/spools/{used_up}/used-up"),
            json!({}),
        )
        .await;
    // An NFC tag is not an RFID tag.
    service
        .post(
            &format!("/api/filament/spools/{red}/tags"),
            json!({ "value": "04:A1" }),
        )
        .await;

    let answer = service.get("/api/filament/spools/untagged").await;

    assert_eq!(codes(&answer, "spools"), [json!(red), json!(white)]);
    assert!(!codes(&answer, "spools").contains(&json!(tagged)));
    assert_eq!(
        answer["spools"][0],
        json!({
            "code": red,
            "color_id": BASIC_RED,
            "name": "Red PLA Basic",
            "place": null,
            "remaining_grams": 1000.0,
        })
    );
}

#[tokio::test]
async fn the_slots_whose_tag_no_spool_has_are_listed_until_one_is_linked() {
    let service = service().await;
    service.reads(H2D, "ams:0", 3, Some(TAG)).await;
    service.reads(H2D, "ams:0", 4, None).await;
    service.reads(H2D, "external:255", 1, Some(OTHER)).await;

    let mut answer = service.get("/api/filament/rfid-tags/unlinked").await;
    let reviews: Vec<Uuid> = answer["slots"]
        .as_array_mut()
        .expect("slots")
        .iter_mut()
        .map(|slot| {
            serde_json::from_value(
                slot.as_object_mut()
                    .expect("slot")
                    .remove("placement_review")
                    .expect("placement review"),
            )
            .expect("placement review UUID")
        })
        .collect();
    assert_eq!(reviews.len(), 2);
    assert_ne!(
        reviews[0], reviews[1],
        "different slots have different proofs"
    );

    assert_eq!(
        answer["slots"],
        json!([
            {
                "printer": H2D,
                "unit_id": 0,
                "slot": 3,
                "holder": null,
                "kind": "bambu_rfid",
                "value": TAG,
                "place": "H2D A",
                "position": 3,
                "filament": "Red PLA Basic",
                "brand": "Bambu Lab",
            },
            {
                "printer": H2D,
                "unit_id": null,
                "slot": null,
                "holder": "external:255",
                "kind": "bambu_rfid",
                "value": OTHER,
                "place": "H2D External right",
                "position": null,
                "filament": "Red PLA Basic",
                "brand": "Bambu Lab",
            },
        ])
    );

    let code = spool(&service, BASIC_RED).await;
    let (status, linked) = service
        .send_reviewed(
            Method::POST,
            &format!("/api/filament/spools/{code}/rfid-tag"),
            Some(in_ams(TAG, 3)),
            Some(&reviews[0].to_string()),
        )
        .await;
    assert_eq!(status, 200, "{linked}");
    // A product the catalog does not have reads by the color's family.
    sqlx::query("update printer_positions set product = 'PLA Galaxy' where tag = $1")
        .bind(OTHER)
        .execute(&service.machines_pool)
        .await
        .expect("product");
    let after = service.get("/api/filament/rfid-tags/unlinked").await;
    assert_eq!(after["slots"].as_array().expect("slots").len(), 1);
    assert_eq!(after["slots"][0]["value"], OTHER);
    assert_eq!(after["slots"][0]["filament"], "Red PLA Galaxy");
}

#[tokio::test]
async fn a_slots_tag_links_to_a_spool_you_have_and_finds_it() {
    let service = service().await;
    service.reads(H2D, "ams:0", 3, Some(TAG)).await;
    let code = spool(&service, BASIC_RED).await;

    let (status, answer) = link(&service, &code, in_ams(&TAG.to_ascii_lowercase(), 3)).await;

    assert_eq!(status, 200, "{answer}");
    assert_eq!(answer["tags"][0]["kind"], "bambu_rfid");
    assert_eq!(answer["tags"][0]["value"], TAG);
    assert_eq!(kinds(&answer), ["added", "tag_added", "moved"]);
    assert_eq!(
        answer["history"][1]["detail"],
        json!({ "kind": "bambu_rfid", "value": TAG })
    );
    let slot = service
        .get(&format!(
            "/api/filament/printer-slot?tag_kind=bambu_rfid&tag={TAG}"
        ))
        .await;
    assert_eq!(slot["spool"]["code"], code);
}

#[tokio::test]
async fn a_link_is_refused_unless_the_slot_reads_the_tag_and_it_is_free() {
    let service = service().await;
    service.reads(H2D, "ams:0", 3, Some(TAG)).await;
    service.reads(H2D, "ams:0", 4, Some(OTHER)).await;
    let first = spool(&service, BASIC_RED).await;
    let second = spool(&service, BASIC_RED).await;

    let (status, answer) = link(&service, &first, in_ams(TAG, 4)).await;
    assert_eq!(status, 409, "not read there: {answer}");
    let (status, answer) = link(&service, &first, in_ams("  ", 3)).await;
    assert_eq!(status, 422, "{answer}");
    let (status, answer) = link(&service, "00000", in_ams(TAG, 3)).await;
    assert_eq!(status, 404, "{answer}");

    let (status, _) = link(&service, &first, in_ams(TAG, 3)).await;
    assert_eq!(status, 200);
    let (status, answer) = link(&service, &second, in_ams(TAG, 3)).await;
    assert_eq!(status, 409, "{answer}");
    assert_eq!(
        answer["error"],
        "That RFID tag is already on another spool."
    );
    let (status, answer) = link(&service, &first, in_ams(OTHER, 4)).await;
    assert_eq!(status, 409, "{answer}");
    assert_eq!(
        answer["error"],
        "This spool already has an RFID tag. Remove it first."
    );

    service
        .post(&format!("/api/filament/spools/{second}/used-up"), json!({}))
        .await;
    let (status, answer) = link(&service, &second, in_ams(OTHER, 4)).await;
    assert_eq!(status, 409, "used up: {answer}");
}

#[tokio::test]
async fn a_wrong_rfid_tag_is_removed_and_linked_to_the_right_spool() {
    let service = service().await;
    service.reads(H2D, "ams:0", 3, Some(TAG)).await;
    let wrong = spool(&service, BASIC_RED).await;
    let right = spool(&service, BASIC_RED).await;
    let (_, linked) = link(&service, &wrong, in_ams(TAG, 3)).await;
    let id = linked["tags"][0]["id"].as_str().expect("id").to_string();

    let (status, removed) = service
        .send(
            Method::DELETE,
            &format!("/api/filament/spools/{wrong}/tags/{id}"),
            None,
        )
        .await;

    assert_eq!(status, 200, "{removed}");
    assert_eq!(removed["tags"], json!([]));
    assert_eq!(
        kinds(&removed),
        ["added", "tag_added", "moved", "tag_removed"]
    );
    assert_eq!(
        removed["history"][3]["detail"],
        json!({ "kind": "bambu_rfid", "value": TAG })
    );
    let unlinked = service.get("/api/filament/rfid-tags/unlinked").await;
    assert_eq!(unlinked["slots"][0]["value"], TAG);
    let (status, answer) = link(&service, &right, in_ams(TAG, 3)).await;
    assert_eq!(status, 200, "{answer}");
}
