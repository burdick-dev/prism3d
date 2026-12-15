//! What a printer's report cannot settle about a position, passed on by Places (#181). The printer
//! service writes `printer_positions`; this test writes its rows directly.

// Only part of the shared service helper is needed.
#[allow(dead_code)]
mod support;

use serde_json::Value;
use serde_json::json;
use support::service;
use uuid::Uuid;

const H3C: Uuid = Uuid::from_u128(1);

#[tokio::test]
async fn a_positions_note_is_passed_on_with_its_place_until_the_unit_is_unplugged() {
    let service = service().await;
    sqlx::query("insert into printers (id, name, model) values ($1, 'H3C', 'H2C')")
        .bind(H3C)
        .execute(&service.pool)
        .await
        .expect("printer");
    for (position, note) in [(1, Some("may_be_on_external_holder")), (2, None)] {
        sqlx::query(
            "insert into printer_positions (printer_id, holder, unit_id, unit_serial, \
             unit_model, position, note) values ($1, 'ams:32', 32, '19C06A510600456', 'AMS 3H', \
             $2, $3)",
        )
        .bind(H3C)
        .bind(position)
        .bind(note)
        .execute(&service.pool)
        .await
        .expect("position");
    }

    let places = service.get("/api/filament/places").await;
    let ams = places["places"]
        .as_array()
        .expect("places")
        .iter()
        .find(|place| place["kind"] == "ams")
        .expect("the AMS 3H is a place");
    assert_eq!(
        ams["notes"],
        json!([{ "position": 1, "note": "may_be_on_external_holder" }]),
        "only the position with a note, by its position in the AMS"
    );

    sqlx::query("update printer_positions set attached = false where printer_id = $1")
        .bind(H3C)
        .execute(&service.pool)
        .await
        .expect("unplug");
    let places = service.get("/api/filament/places").await;
    let ams = places["places"]
        .as_array()
        .expect("places")
        .iter()
        .find(|place| place["kind"] == "ams")
        .expect("the AMS 3H is still a place");
    assert_eq!(
        ams["notes"],
        Value::Array(Vec::new()),
        "an unplugged unit has none"
    );
}
