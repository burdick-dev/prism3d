//! A spool a printer reports in a slot (#12): added with its RFID tag and what is left, then
//! found by that tag; and a slot no spool has, matched to its catalog color.

use crate::support;

use reqwest::Method;
use serde_json::Value;
use serde_json::json;
use support::BASIC_RED;
use support::Service;
use support::service;
use uuid::Uuid;

const TAG: &str = "A1B2C3D4E5F60718293A4B5C6D7E8F90";
const H2D: Uuid = Uuid::from_u128(1);
const AMS_SLOT: i32 = 3;

fn slot_path(tag: &str) -> String {
    format!(
        "/api/filament/printer-slot?tag_kind=bambu_rfid&tag={tag}\
         &brand=Bambu%20Lab&product=PLA%20Basic&color=%23C42F22"
    )
}

async fn report_tag(service: &Service) {
    service.reads(H2D, "ams:0", AMS_SLOT, Some(TAG)).await;
    sqlx::query("update printers set status = 'ready' where id = $1")
        .bind(H2D)
        .execute(&service.machines_pool)
        .await
        .expect("printer online");
}

async fn review_tag(service: &Service) -> String {
    service
        .slot_review(H2D, "ams:0", AMS_SLOT)
        .await
        .expect("review for the live RFID slot")
}

#[tokio::test]
async fn standalone_has_no_printer_slot_or_live_tag_discovery() {
    let service = support::standalone().await;
    assert_eq!(service.fetch(&slot_path(TAG)).await.status(), 404);
    assert_eq!(
        service
            .fetch("/api/filament/rfid-tags/unlinked")
            .await
            .status(),
        404
    );
}

#[tokio::test]
async fn a_slot_added_as_a_spool_is_found_by_its_rfid_tag() {
    let service = service().await;
    let before = service.get(&slot_path(TAG)).await;
    assert_eq!(before["spool"], Value::Null);
    assert_eq!(
        before["color"],
        json!({ "filament_id": "bambu-pla-basic", "color_id": BASIC_RED })
    );

    report_tag(&service).await;
    let review = review_tag(&service).await;
    let code = service
        .add_reviewed(
            json!({
                "color_id": BASIC_RED,
                "starting_weight_grams": 1000,
                "remaining_weight_grams": 800,
                "bought_as": "spool",
                "rfid_tag": {
                    "kind": "bambu_rfid",
                    "value": TAG.to_ascii_lowercase(),
                    "printer": H2D,
                    "unit_id": 0,
                    "slot": AMS_SLOT,
                },
            }),
            Some(&review),
        )
        .await;

    let after = service.get(&slot_path(TAG)).await;
    assert_eq!(after["spool"]["code"], code);
    assert_eq!(after["spool"]["color_name"], "Red");
    assert_eq!(after["spool"]["remaining_weight_grams"], 800.0);
    let page = service.get(&format!("/api/filament/spools/{code}")).await;
    assert_eq!(page["tags"][0]["kind"], "bambu_rfid");
    assert_eq!(page["tags"][0]["value"], TAG);
    assert_eq!(page["place"]["path"], "H2D A, position 3");
}

#[tokio::test]
async fn a_tag_already_on_a_spool_is_refused_for_another() {
    let service = service().await;
    report_tag(&service).await;
    let form = json!({
        "color_id": BASIC_RED,
        "starting_weight_grams": 1000,
        "bought_as": "spool",
        "rfid_tag": { "kind": "bambu_rfid", "value": TAG, "printer": H2D, "unit_id": 0, "slot": AMS_SLOT },
    });
    let review = review_tag(&service).await;
    let original = service.add_reviewed(form.clone(), Some(&review)).await;
    // Review the now-occupied slot so the second add reaches the duplicate-tag check.
    let review = review_tag(&service).await;
    let (status, answer) = service
        .send_reviewed(
            Method::POST,
            "/api/filament/spools",
            Some(form),
            Some(&review),
        )
        .await;
    assert_eq!(status, 409, "{answer}");
    assert_eq!(answer.get("code"), None, "not a stale placement review");
    let after = service.get(&slot_path(TAG)).await;
    assert_eq!(after["spool"]["code"], original);
    assert_eq!(
        service.get("/api/filament/spools").await["counts"]["spools"],
        1,
        "the duplicate did not add stock"
    );
}

#[tokio::test]
async fn a_slot_without_a_tag_or_a_known_product_matches_nothing() {
    let service = service().await;
    let bare = service.get("/api/filament/printer-slot").await;
    assert_eq!(
        bare,
        json!({ "spool": null, "placed": null, "color": null, "place": null, "placement_review": null })
    );
    let unknown = service
        .get("/api/filament/printer-slot?brand=Bambu%20Lab&product=PLA%20Galaxy&color=%23C42F22")
        .await;
    assert_eq!(unknown["color"], Value::Null);
}

#[tokio::test]
async fn a_slot_without_a_holder_names_its_printers_external_holder() {
    let service = service().await;
    let printer = Uuid::from_u128(9);
    sqlx::query("insert into printers (id, name, model) values ($1, 'H2D Workshop', 'H2D')")
        .bind(printer)
        .execute(&service.machines_pool)
        .await
        .expect("printer");
    let slot = service
        .get(&format!("/api/filament/printer-slot?printer={printer}"))
        .await;
    assert_eq!(slot["place"]["name"], "H2D Workshop External");
    assert_eq!(slot["place"]["position"], Value::Null);
    assert_eq!(slot["spool"], Value::Null);
    assert_eq!(slot["placed"], Value::Null);
    let places = service.get("/api/filament/places").await;
    let listed = places["places"]
        .as_array()
        .expect("places")
        .iter()
        .any(|place| place["code"] == slot["place"]["code"]);
    assert!(listed, "{places}");
}
