//! A spool a printer reports in a slot (#12): added with its RFID tag and what is left, then
//! found by that tag; and a slot no spool has, matched to its catalog color.

use crate::support;

use serde_json::Value;
use serde_json::json;
use support::BASIC_RED;
use support::service;
use uuid::Uuid;

const TAG: &str = "A1B2C3D4E5F60718293A4B5C6D7E8F90";
const H2D: Uuid = Uuid::from_u128(1);

fn slot_path(tag: &str) -> String {
    format!(
        "/api/filament/printer-slot?tag_kind=bambu_rfid&tag={tag}\
         &brand=Bambu%20Lab&product=PLA%20Basic&color=%23C42F22"
    )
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

    service.reads(H2D, "ams:0", 3, Some(TAG)).await;
    let code = service
        .add(json!({
            "color_id": BASIC_RED,
            "starting_weight_grams": 1000,
            "remaining_weight_grams": 800,
            "bought_as": "spool",
            "rfid_tag": {
                "kind": "bambu_rfid",
                "value": TAG.to_ascii_lowercase(),
                "printer": H2D,
                "unit_id": 0,
                "slot": 3,
            },
        }))
        .await;

    let after = service.get(&slot_path(TAG)).await;
    assert_eq!(after["spool"]["code"], code);
    assert_eq!(after["spool"]["color_name"], "Red");
    assert_eq!(after["spool"]["remaining_weight_grams"], 800.0);
    let page = service.get(&format!("/api/filament/spools/{code}")).await;
    assert_eq!(page["tags"][0]["kind"], "bambu_rfid");
    assert_eq!(page["tags"][0]["value"], TAG);
}

#[tokio::test]
async fn a_tag_already_on_a_spool_is_refused_for_another() {
    let service = service().await;
    service.reads(H2D, "ams:0", 3, Some(TAG)).await;
    let form = json!({
        "color_id": BASIC_RED,
        "starting_weight_grams": 1000,
        "bought_as": "spool",
        "rfid_tag": { "kind": "bambu_rfid", "value": TAG, "printer": H2D, "unit_id": 0, "slot": 3 },
    });
    service.add(form.clone()).await;
    let (status, answer) = service.post("/api/filament/spools", form).await;
    assert_eq!(status, 409, "{answer}");
    assert_eq!(
        answer["error"],
        "That RFID tag is already on another spool."
    );
}

#[tokio::test]
async fn a_slot_without_a_tag_or_a_known_product_matches_nothing() {
    let service = service().await;
    let bare = service.get("/api/filament/printer-slot").await;
    assert_eq!(
        bare,
        json!({ "spool": null, "placed": null, "color": null, "place": null })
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
        .execute(&service.pool)
        .await
        .expect("printer");
    let slot = service
        .get(&format!("/api/filament/printer-slot?printer={printer}"))
        .await;
    assert_eq!(slot["place"]["name"], "H2D Workshop External");
    assert_eq!(slot["place"]["position"], Value::Null);
    let places = service.get("/api/filament/places").await;
    let listed = places["places"]
        .as_array()
        .expect("places")
        .iter()
        .any(|place| place["code"] == slot["place"]["code"]);
    assert!(listed, "{places}");
}
