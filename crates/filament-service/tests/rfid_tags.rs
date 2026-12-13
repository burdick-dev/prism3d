//! RFID tags linked from a printer's slot (#123 step 7, #12): a tag is linked only while the
//! printer reads it in that slot, to a new spool or to one of yours without an RFID tag; the slots
//! whose tag no spool has and the spools without a tag are listed for picking; and an RFID tag
//! can be removed, keeping its history.

// The RFID tags need only part of the shared service helper.
#[allow(dead_code)]
mod support;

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
/// The live-slot refusal.
const NOT_READ: &str =
    "The printer does not read that RFID tag in that slot now. Load the spool there and try again.";
const JADE_WHITE: &str = "0f6c2f6e-0001-4000-8000-000000000002";

/// The tag as read in position `slot` of the H2D's AMS unit 0.
fn in_ams(tag: &str, slot: i32) -> Value {
    json!({ "kind": "bambu_rfid", "value": tag, "printer": H2D, "unit_id": 0, "slot": slot })
}

async fn spool(service: &Service, color: &str) -> i64 {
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
    sqlx::query_scalar("select count(*) from spools")
        .fetch_one(&service.pool)
        .await
        .expect("count")
}

async fn link(service: &Service, number: i64, tag: Value) -> (u16, Value) {
    service
        .post(&format!("/api/filament/spools/{number}/rfid-tag"), tag)
        .await
}

fn numbers(answer: &Value, list: &str) -> Vec<Value> {
    answer[list]
        .as_array()
        .expect("list")
        .iter()
        .map(|item| item["number"].clone())
        .collect()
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
        let (status, answer) = service.post("/api/filament/spools", new_spool(tag)).await;
        assert_eq!(status, 409, "{answer}");
        assert_eq!(answer["error"], NOT_READ);
    }
    assert_eq!(count(&service).await, 0, "a refused tag adds no spool");

    service
        .add(new_spool(in_ams(&TAG.to_ascii_lowercase(), 3)))
        .await;
    let on_holder =
        json!({ "kind": "bambu_rfid", "value": OTHER, "printer": H2D, "holder": "external:255" });
    service.add(new_spool(on_holder)).await;

    // An AMS unplugged keeps what it last read, but no longer reads it.
    sqlx::query("update printer_positions set attached = false, tag = $1 where position = 3")
        .bind(FRESH)
        .execute(&service.pool)
        .await
        .expect("unplugged");
    let (status, answer) = service
        .post("/api/filament/spools", new_spool(in_ams(FRESH, 3)))
        .await;
    assert_eq!(status, 409, "{answer}");
    assert_eq!(answer["error"], NOT_READ);
}

#[tokio::test]
async fn a_report_from_before_a_link_does_not_move_the_spool_but_a_later_one_does() {
    let service = service().await;
    let number = spool(&service, BASIC_RED).await;
    // The printer reads the tag in position 3 before anyone links it; no spool has it, so the
    // report is not applied yet.
    service.reads(H2D, "ams:0", 3, Some(TAG)).await;

    let (status, linked) = link(&service, number, in_ams(TAG, 3)).await;
    assert_eq!(status, 200, "{linked}");

    let page = service.get(&format!("/api/filament/spools/{number}")).await;
    assert_eq!(
        page["place"],
        Value::Null,
        "the report came before the link"
    );

    sqlx::query("update printer_positions set seen_at = now() where position = 3")
        .execute(&service.pool)
        .await
        .expect("seen again");
    let page = service.get(&format!("/api/filament/spools/{number}")).await;
    assert_eq!(page["place"]["name"], "H2D A", "{page}");
    assert_eq!(page["place"]["position"], 3);
}

#[tokio::test]
async fn your_spools_without_an_rfid_tag_are_listed_for_a_slot() {
    let service = service().await;
    service.reads(H2D, "ams:0", 1, Some(TAG)).await;
    let tagged = service.add(new_spool(in_ams(TAG, 1))).await;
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

    assert_eq!(numbers(&answer, "spools"), [json!(red), json!(white)]);
    assert!(!numbers(&answer, "spools").contains(&json!(tagged)));
    assert_eq!(
        answer["spools"][0],
        json!({
            "number": red,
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

    let answer = service.get("/api/filament/rfid-tags/unlinked").await;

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

    let number = spool(&service, BASIC_RED).await;
    let (status, linked) = link(&service, number, in_ams(TAG, 3)).await;
    assert_eq!(status, 200, "{linked}");
    // A product the catalog does not have reads by the color's family.
    sqlx::query("update printer_positions set product = 'PLA Galaxy' where tag = $1")
        .bind(OTHER)
        .execute(&service.pool)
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
    let number = spool(&service, BASIC_RED).await;

    let (status, answer) = link(&service, number, in_ams(&TAG.to_ascii_lowercase(), 3)).await;

    assert_eq!(status, 200, "{answer}");
    assert_eq!(answer["tags"][0]["kind"], "bambu_rfid");
    assert_eq!(answer["tags"][0]["value"], TAG);
    assert_eq!(kinds(&answer), ["added", "tag_added"]);
    assert_eq!(
        answer["history"][1]["detail"],
        json!({ "kind": "bambu_rfid", "value": TAG })
    );
    let slot = service
        .get(&format!(
            "/api/filament/printer-slot?tag_kind=bambu_rfid&tag={TAG}"
        ))
        .await;
    assert_eq!(slot["spool"]["number"], number);
}

#[tokio::test]
async fn a_link_is_refused_unless_the_slot_reads_the_tag_and_it_is_free() {
    let service = service().await;
    service.reads(H2D, "ams:0", 3, Some(TAG)).await;
    service.reads(H2D, "ams:0", 4, Some(OTHER)).await;
    let first = spool(&service, BASIC_RED).await;
    let second = spool(&service, BASIC_RED).await;

    let (status, answer) = link(&service, first, in_ams(TAG, 4)).await;
    assert_eq!(status, 409, "not read there: {answer}");
    let (status, answer) = link(&service, first, in_ams("  ", 3)).await;
    assert_eq!(status, 422, "{answer}");
    let (status, answer) = link(&service, 999, in_ams(TAG, 3)).await;
    assert_eq!(status, 404, "{answer}");

    let (status, _) = link(&service, first, in_ams(TAG, 3)).await;
    assert_eq!(status, 200);
    let (status, answer) = link(&service, second, in_ams(TAG, 3)).await;
    assert_eq!(status, 409, "{answer}");
    assert_eq!(
        answer["error"],
        "That RFID tag is already on another spool."
    );
    let (status, answer) = link(&service, first, in_ams(OTHER, 4)).await;
    assert_eq!(status, 409, "{answer}");
    assert_eq!(
        answer["error"],
        "This spool already has an RFID tag. Remove it first."
    );

    service
        .post(&format!("/api/filament/spools/{second}/used-up"), json!({}))
        .await;
    let (status, answer) = link(&service, second, in_ams(OTHER, 4)).await;
    assert_eq!(status, 409, "used up: {answer}");
}

#[tokio::test]
async fn a_wrong_rfid_tag_is_removed_and_linked_to_the_right_spool() {
    let service = service().await;
    service.reads(H2D, "ams:0", 3, Some(TAG)).await;
    let wrong = spool(&service, BASIC_RED).await;
    let right = spool(&service, BASIC_RED).await;
    let (_, linked) = link(&service, wrong, in_ams(TAG, 3)).await;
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
    assert_eq!(kinds(&removed), ["added", "tag_added", "tag_removed"]);
    assert_eq!(
        removed["history"][2]["detail"],
        json!({ "kind": "bambu_rfid", "value": TAG })
    );
    let unlinked = service.get("/api/filament/rfid-tags/unlinked").await;
    assert_eq!(unlinked["slots"][0]["value"], TAG);
    let (status, answer) = link(&service, right, in_ams(TAG, 3)).await;
    assert_eq!(status, 200, "{answer}");
}
