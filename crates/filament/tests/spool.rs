//! The rules Add a spool must meet before anything is stored.

use filament::spool::BoughtAs;
use filament::spool::NewSpools;
use filament::spool::Of;
use filament::spool::Price;
use filament::spool::Refusal;
use filament::spool::Start;
use rust_decimal::Decimal;
use serde_json::json;

fn form(fields: serde_json::Value) -> NewSpools {
    let mut base = json!({
        "color_id": "0f6c2f6e-0001-4000-8000-000000000001",
        "starting_weight_grams": 1000,
        "bought_as": "spool",
    });
    for (key, value) in fields.as_object().expect("fields") {
        base[key] = value.clone();
    }
    serde_json::from_value(base).expect("form")
}

#[test]
fn a_spool_as_the_form_sends_it_is_kept_with_blank_text_left_out() {
    let checked = form(json!({
        "empty_spool_weight_grams": 145,
        "price": 24.99,
        "currency": "usd",
        "seller": "  Polymaker ",
        "order_number": " 112-4471 ",
        "bought_on": "2026-12-11",
        "lot": "   ",
        "nfc_tag": "04:A2:5B:7C:91:3E:80",
    }))
    .check()
    .expect("checked");
    assert_eq!(checked.count, 1);
    assert_eq!(checked.bought_as, BoughtAs::Spool);
    assert_eq!(checked.starting_weight_grams, Decimal::from(1000));
    assert_eq!(checked.own_spool_weight_grams, Some(Decimal::from(145)));
    assert_eq!(
        checked.price,
        Some(Price {
            amount: Decimal::new(2499, 2),
            currency: "USD".to_string(),
        })
    );
    assert_eq!(checked.seller.as_deref(), Some("Polymaker"));
    assert_eq!(
        checked.bought_on.map(|day| day.to_string()).as_deref(),
        Some("2026-12-11")
    );
    assert_eq!(checked.order_number.as_deref(), Some("112-4471"));
    assert_eq!(checked.lot, None);
    assert_eq!(checked.nfc_tag.as_deref(), Some("04:A2:5B:7C:91:3E:80"));
}

#[test]
fn a_refill_is_added_without_a_spool_of_its_own() {
    let refill = form(json!({ "bought_as": "refill", "count": 3 }))
        .check()
        .expect("checked");
    assert_eq!(refill.bought_as, BoughtAs::Refill);
    assert_eq!(refill.own_spool_weight_grams, None);
    assert_eq!(refill.count, 3);
    assert_eq!(
        form(json!({ "bought_as": "refill", "empty_spool_weight_grams": 250 })).check(),
        Err(Refusal::RefillHasNoSpool)
    );
    assert_eq!(
        Refusal::RefillHasNoSpool.message(),
        "A refill has no spool of its own, so it has no empty spool weight."
    );
}

#[test]
fn a_form_that_breaks_a_rule_is_refused_with_the_reason() {
    let cases = [
        (json!({ "count": 0 }), Refusal::Count),
        (json!({ "count": 51 }), Refusal::Count),
        (
            json!({ "starting_weight_grams": 0 }),
            Refusal::StartingWeight,
        ),
        (
            json!({ "empty_spool_weight_grams": -1 }),
            Refusal::EmptySpoolWeight,
        ),
        (json!({ "price": -1, "currency": "USD" }), Refusal::Price),
        (
            json!({ "price": 10, "currency": "dollars" }),
            Refusal::Currency,
        ),
        (json!({ "price": 10 }), Refusal::PriceWithoutCurrency),
        (json!({ "currency": "USD" }), Refusal::PriceWithoutCurrency),
        (
            json!({ "count": 2, "nfc_tag": "04:A2" }),
            Refusal::TagForManySpools,
        ),
        (
            json!({ "size": { "weight": -1, "diameter": 1.75, "refill": false } }),
            Refusal::Size,
        ),
        (
            json!({ "size": { "weight": 1000, "diameter": 0, "refill": false } }),
            Refusal::Size,
        ),
        (
            json!({ "size": { "weight": 1000, "diameter": 1.75, "refill": true } }),
            Refusal::Size,
        ),
    ];
    for (fields, refusal) in cases {
        let checked = form(fields.clone()).check();
        assert_eq!(checked, Err(refusal.clone()), "{fields}");
        assert!(!refusal.message().is_empty());
    }
    // A blank tag is no tag, so many spools can be added with it.
    assert!(form(json!({ "count": 2, "nfc_tag": " " })).check().is_ok());
}

#[test]
fn a_form_with_an_unknown_kind_of_purchase_is_not_read() {
    let unknown = serde_json::from_value::<NewSpools>(json!({
        "color_id": "0f6c2f6e-0001-4000-8000-000000000001",
        "starting_weight_grams": 1000,
        "bought_as": "box",
    }));
    assert!(unknown.is_err());
    assert_eq!(BoughtAs::Cardboard.as_str(), "cardboard");
}

#[test]
fn weights_and_prices_are_kept_at_the_scale_they_are_stored_at() {
    let checked = form(json!({
        "starting_weight_grams": 1000.00049,
        "empty_spool_weight_grams": 145.0004,
        "price": 24.994,
        "currency": "EUR",
    }))
    .check()
    .expect("checked");
    assert_eq!(checked.starting_weight_grams, Decimal::new(1_000_000, 3));
    assert_eq!(
        checked.own_spool_weight_grams,
        Some(Decimal::new(145_000, 3))
    );
    assert_eq!(
        checked.price.map(|price| price.amount),
        Some(Decimal::new(2499, 2))
    );
    assert_eq!(
        form(json!({ "starting_weight_grams": 0.0004 })).check(),
        Err(Refusal::StartingWeight)
    );
    // Just below 0 is still below 0, though it rounds to 0.
    assert_eq!(
        form(json!({ "price": -0.004, "currency": "EUR" })).check(),
        Err(Refusal::Price)
    );
    assert_eq!(
        form(json!({ "empty_spool_weight_grams": -0.0004 })).check(),
        Err(Refusal::EmptySpoolWeight)
    );
}

#[test]
fn a_spool_from_a_printer_keeps_its_rfid_tag_and_what_is_left() {
    let checked = form(json!({
        "rfid_tag": {
            "kind": "bambu_rfid",
            "value": " a1b2c3d4 ",
            "printer": "00000000-0000-0000-0000-000000000001",
            "unit_id": 0,
            "slot": 3,
        },
        "remaining_weight_grams": 800,
    }))
    .check()
    .expect("checked");
    let tag = checked.rfid_tag.expect("tag");
    assert_eq!(
        (tag.kind.as_str(), tag.value.as_str()),
        ("bambu_rfid", "A1B2C3D4")
    );
    assert_eq!((tag.slot.unit_id, tag.slot.slot), (Some(0), Some(3)));
    assert_eq!(tag.slot.holder, None);
    assert_eq!(checked.remaining_weight_grams, Decimal::from(800));
    let new = form(json!({})).check().expect("checked");
    assert_eq!(new.remaining_weight_grams, Decimal::from(1000));
}

#[test]
fn what_is_left_is_more_than_nothing_and_no_more_than_the_starting_weight_and_a_tag_is_for_one_spool()
 {
    for left in [json!(-1), json!(0), json!(0.0001), json!(1000.001)] {
        let refused = form(json!({ "remaining_weight_grams": left })).check();
        assert_eq!(refused, Err(Refusal::RemainingWeight));
    }
    assert_eq!(
        Refusal::RemainingWeight.message(),
        "What is left must be more than 0 g and no more than the starting weight."
    );
    let tagged = form(
        json!({ "count": 2, "rfid_tag": { "kind": "bambu_rfid", "value": "A1", "printer": "00000000-0000-0000-0000-000000000001" } }),
    );
    assert_eq!(tagged.check(), Err(Refusal::TagForManySpools));
    let unknown = json!({
        "color_id": "0f6c2f6e-0001-4000-8000-000000000001",
        "starting_weight_grams": 1000,
        "bought_as": "spool",
        "rfid_tag": { "kind": "someone_else", "value": "A1", "printer": "00000000-0000-0000-0000-000000000001" },
    });
    assert!(serde_json::from_value::<NewSpools>(unknown).is_err());
    let nowhere = json!({
        "color_id": "0f6c2f6e-0001-4000-8000-000000000001",
        "starting_weight_grams": 1000,
        "bought_as": "spool",
        "rfid_tag": { "kind": "bambu_rfid", "value": "A1" },
    });
    assert!(
        serde_json::from_value::<NewSpools>(nowhere).is_err(),
        "a tag comes with the slot it is read in"
    );
}

#[test]
fn a_spool_is_a_catalog_color_or_a_custom_spool_but_not_both() {
    let custom =
        json!({ "from": { "filament": "bambu-pla-basic" }, "values": { "color.name": "Gray" } });
    let checked = form(json!({ "color_id": null, "custom": custom }))
        .check()
        .expect("custom");
    let Of::Custom(found) = checked.of else {
        panic!("a custom spool");
    };
    assert_eq!(
        found.from,
        Some(Start::Filament("bambu-pla-basic".to_string()))
    );
    assert_eq!(found.values["color.name"], "Gray");
    for fields in [json!({ "custom": custom }), json!({ "color_id": null })] {
        assert_eq!(form(fields).check(), Err(Refusal::Of));
    }
    assert_eq!(
        Refusal::Of.message(),
        "Choose a color from the catalog, or add a custom spool."
    );
}

#[test]
fn a_spool_on_order_has_no_place_tag_or_use_until_it_is_received() {
    let ordered = form(json!({ "on_order": true, "count": 3 }))
        .check()
        .expect("checked");
    assert!(ordered.on_order);
    assert!(!form(json!({})).check().expect("checked").on_order);
    for fields in [
        json!({ "place": "K7Q" }),
        json!({ "position": 1 }),
        json!({ "nfc_tag": "04:A2" }),
        json!({ "rfid_tag": { "kind": "bambu_rfid", "value": "A1", "printer": "00000000-0000-0000-0000-000000000001" } }),
        json!({ "remaining_weight_grams": 600 }),
    ] {
        let mut fields = fields;
        fields["on_order"] = json!(true);
        assert_eq!(
            form(fields.clone()).check(),
            Err(Refusal::OnOrder),
            "{fields}"
        );
        fields["on_order"] = json!(false);
        assert_ne!(
            form(fields.clone()).check(),
            Err(Refusal::OnOrder),
            "{fields}"
        );
    }
    assert_eq!(
        Refusal::OnOrder.message(),
        "A spool on order has no place, tag or use until it is received."
    );
}
