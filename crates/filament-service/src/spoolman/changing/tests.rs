use axum::body::to_bytes;
use serde_json::json;

use super::*;

fn fields(value: Value) -> Fields {
    match value {
        Value::Object(fields) => fields,
        _ => unreachable!(),
    }
}

async fn said(response: Response) -> (u16, Value) {
    let status = response.status().as_u16();
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    (status, serde_json::from_slice(&bytes).unwrap())
}

fn spool() -> Value {
    json!({
        "id": 57,
        "filament": { "id": 12 },
        "last_used": "2026-12-18T09:15:02Z",
        "extra": { "code": "\"K7Q2M\"" },
    })
}

fn grams(grams: i64) -> Decimal {
    Decimal::from(grams)
}

#[test]
fn a_change_is_read_as_home_assistant_sends_it() {
    let sent = fields(json!({
        "remaining_weight": 812.4, "initial_weight": 1000, "spool_weight": 196, "price": 24.99,
        "location": "Shelf A", "lot_nr": "52342", "comment": "", "archived": false,
    }));
    let changes = changes(&sent, &spool()).expect("read");
    assert_eq!(changes.location, Some(Some("Shelf A".to_string())));
    assert_eq!(changes.remaining, decimal(812.4).ok());
    assert_eq!(changes.initial, Some(grams(1000)));
    assert_eq!(changes.empty, Some(grams(196)));
    assert_eq!(changes.price, Some(decimal(24.99).ok()));
    assert_eq!(changes.lot, Some(Some("52342".to_string())));
    assert_eq!(changes.comment, Some(None), "an empty comment clears it");
    assert_eq!(changes.archived, Some(false));
    assert!(changes.edits());
}

#[test]
fn a_null_clears_a_price_and_a_location_and_nothing_else_changes_what_is_left_out() {
    let sent = fields(json!({ "price": null, "location": null }));
    let changes = changes(&sent, &spool()).expect("read");
    assert_eq!(changes.price, Some(None));
    assert_eq!(changes.location, Some(None));
    let nothing = changes_of(json!({}));
    assert_eq!(nothing, Changes::default());
    assert!(!nothing.edits());
}

fn changes_of(sent: Value) -> Changes {
    changes(&fields(sent), &spool()).expect("read")
}

#[test]
fn what_is_left_is_the_remaining_weight_or_the_used_weight_off_the_start() {
    assert_eq!(
        changes_of(json!({ "remaining_weight": 300 })).left(grams(1000)),
        Some(grams(300))
    );
    assert_eq!(
        changes_of(json!({ "used_weight": 300 })).left(grams(1000)),
        Some(grams(700))
    );
    let restarted = changes_of(json!({ "used_weight": 300, "initial_weight": 750 }));
    assert_eq!(restarted.left(grams(1000)), Some(grams(450)));
    assert_eq!(
        changes_of(json!({ "used_weight": 1300 })).left(grams(1000)),
        Some(Decimal::ZERO)
    );
    assert_eq!(changes_of(json!({ "lot_nr": "1" })).left(grams(1000)), None);
}

#[tokio::test]
async fn a_change_prism3d_does_not_make_is_refused_unless_it_repeats_the_spool() {
    let repeated = json!({
        "filament_id": 12, "last_used": "2026-12-18T09:15:02Z", "first_used": null,
        "extra": { "code": "\"K7Q2M\"" },
    });
    assert_eq!(changes_of(repeated), Changes::default());
    let (status, body) =
        said(changes(&fields(json!({ "filament_id": 13 })), &spool()).unwrap_err()).await;
    assert_eq!(status, 400);
    assert!(body["message"].as_str().unwrap().contains("filament_id"));
    let (status, _) = said(
        changes(
            &fields(json!({ "first_used": "2026-01-01T00:00:00Z" })),
            &spool(),
        )
        .unwrap_err(),
    )
    .await;
    assert_eq!(status, 400);
    let (status, body) = said(
        changes(
            &fields(json!({ "remaining_weight": 1, "used_weight": 1 })),
            &spool(),
        )
        .unwrap_err(),
    )
    .await;
    assert_eq!(status, 400);
    assert_eq!(
        body["message"],
        "Only specify either remaining_weight or used_weight."
    );
}
