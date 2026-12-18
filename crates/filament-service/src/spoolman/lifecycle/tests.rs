use axum::body::to_bytes;
use chrono::DateTime;
use rust_decimal::Decimal;
use sqlx::types::Json;

use super::*;
use crate::details::Stored;
use crate::public_api::spool_reads::Row;

/// A spool as the public API reads it, of the catalog color `color`, or custom.
pub fn read(color: Option<&str>) -> Read {
    let row = Row {
        id: Uuid::nil(),
        number: 57,
        code: "K7Q2M".to_string(),
        details: Json(Stored::default()),
        color_id: color.map(str::to_string),
        remaining_grams: 612.4,
        starting_grams: 1000.0,
        bought_as: "refill".to_string(),
        empty_grams: None,
        bought_on: None,
        seller: None,
        order_number: None,
        price: Some("24.99".to_string()),
        currency: Some("USD".to_string()),
        lot: None,
        notes: None,
        created_at: DateTime::UNIX_EPOCH,
        updated_at: DateTime::UNIX_EPOCH,
        archived_at: None,
        removed_at: None,
        place_code: None,
        place_name: None,
        spot_column: None,
        spot_row: None,
        position: None,
        home_code: None,
        home_name: None,
        home_column: None,
        home_row: None,
    };
    Read {
        row,
        tags: Vec::new(),
        drying: None,
    }
}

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

fn grams(grams: f64) -> Option<Decimal> {
    Decimal::try_from(grams).ok()
}

#[test]
fn a_new_spool_is_read_as_spoolman_sends_one() {
    let sent = fields(json!({
        "filament_id": 12, "initial_weight": 750, "spool_weight": 196, "used_weight": 50,
        "price": 19.5, "location": "Shelf A", "lot_nr": "52342", "comment": " Opened ",
        "archived": false, "first_used": null, "extra": {},
    }));
    let asked = asked(&sent).expect("read");
    assert_eq!(
        asked,
        Asked {
            filament: 12,
            initial: Some(750.0),
            empty: Some(196.0),
            remaining: None,
            used: Some(50.0),
            price: Some(19.5),
            location: Some("Shelf A".to_string()),
            lot: Some("52342".to_string()),
            comment: Some("Opened".to_string()),
            archived: false,
        }
    );
}

#[tokio::test]
async fn a_new_spool_refuses_what_prism3d_sets_and_both_weights() {
    let (status, body) = said(
        asked(&fields(
            json!({ "filament_id": 1, "last_used": "2026-12-18T09:15:02Z" }),
        ))
        .unwrap_err(),
    )
    .await;
    assert_eq!(
        (status, body["message"].as_str()),
        (400, Some(SET_BY_PRISM3D))
    );
    let both = fields(json!({ "filament_id": 1, "remaining_weight": 1, "used_weight": 2 }));
    let (status, body) = said(asked(&both).unwrap_err()).await;
    assert_eq!(status, 400);
    assert_eq!(
        body["message"],
        "Only specify either remaining_weight or used_weight."
    );
    let (status, _) = said(asked(&fields(json!({}))).unwrap_err()).await;
    assert_eq!(status, 422, "a filament_id is required");
}

#[test]
fn a_spool_of_a_catalog_color_is_one_more_like_the_spool_it_is_shown_from() {
    let color = "0b7e6a3c-2a6f-4c55-9a0f-3c1d2b9a8e10";
    let key = json!({ "color_id": color, "weight": 1000.0, "diameter": 1.75 });
    let asked = Asked {
        filament: 12,
        used: Some(1200.0),
        price: Some(20.0),
        ..Asked::default()
    };
    let new = new_spool(&asked, &key, &read(Some(color))).expect("new");
    assert_eq!(new.color_id, Uuid::parse_str(color).ok());
    assert_eq!(new.like.as_deref(), Some("K7Q2M"));
    assert!(new.custom.is_none() && new.size.is_none());
    assert_eq!(new.starting_weight_grams, Decimal::from(1000));
    assert_eq!(
        new.remaining_weight_grams,
        Some(Decimal::ZERO),
        "never below zero"
    );
    assert_eq!(new.bought_as, BoughtAs::Refill);
    assert_eq!(
        (new.price, new.currency.as_deref()),
        (grams(20.0), Some("USD"))
    );
}

#[test]
fn a_spool_of_a_custom_filament_starts_from_the_spool_it_is_shown_from() {
    let key = json!({ "color_id": null, "weight": null, "diameter": 2.85 });
    let asked = Asked {
        filament: 12,
        initial: Some(750.0),
        remaining: Some(700.0),
        empty: Some(196.0),
        ..Asked::default()
    };
    let new = new_spool(&asked, &key, &read(None)).expect("new");
    assert_eq!(new.color_id, None);
    let custom = new.custom.expect("custom");
    assert_eq!(custom.from, Some(Start::Spool(SpoolCode::from("K7Q2M"))));
    let size = new.size.expect("size");
    assert_eq!(
        (size.weight, size.diameter, size.refill),
        (750.0, 2.85, true)
    );
    assert_eq!(new.remaining_weight_grams, grams(700.0));
    assert_eq!(new.empty_spool_weight_grams, grams(196.0));
    let unweighed = Asked::default();
    let new = new_spool(&unweighed, &key, &read(None)).expect("new");
    assert_eq!(
        new.starting_weight_grams,
        Decimal::from(1000),
        "the spool's own start"
    );
}

#[tokio::test]
async fn a_price_needs_a_currency_to_keep_it_in() {
    let mut like = read(None);
    like.row.currency = None;
    let asked = Asked {
        price: Some(20.0),
        ..Asked::default()
    };
    let key = json!({ "diameter": 1.75 });
    let refused = new_spool(&asked, &key, &like).expect_err("refused");
    let (status, body) = said(refused).await;
    assert_eq!(status, 400);
    assert!(body["message"].as_str().unwrap().contains("currency"));
}
