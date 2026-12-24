use filament::catalog::Range;
use filament::details::Details;
use filament::spool_change::SpoolEdit;
use rust_decimal::Decimal;
use serde_json::json;

use super::patched;
use crate::public_api::spool_request::Reading;

fn pointers(reading: &Reading) -> Vec<&str> {
    reading
        .errors
        .iter()
        .map(|error| error.pointer.as_str())
        .collect()
}

fn stored() -> SpoolEdit {
    SpoolEdit {
        starting_weight_grams: Decimal::from(1000),
        empty_spool_weight_grams: Some(Decimal::from(200)),
        bought_on: None,
        seller: Some("Shop".to_string()),
        order_number: None,
        price: Some(Decimal::from(20)),
        currency: Some("EUR".to_string()),
        lot: None,
        notes: Some("old".to_string()),
    }
}

#[test]
fn a_patch_changes_what_it_names_and_clears_what_it_sets_to_null() {
    let mut details = Details::default();
    details.filament.nozzle = Some(Range {
        min: Some(200.0),
        max: Some(230.0),
    });
    let patch = json!({
        "purchase": { "price": { "amount": "22.49", "currency": "EUR" }, "seller": null },
        "filament": { "nozzle_temperature": { "min": { "value": 410, "unit": "F" } }, "brand": null },
        "amount": { "starting": { "value": 2, "unit": "lb" } },
        "notes": null
    });
    let mut reading = Reading::default();
    let (form, edits) = patched(&patch, stored(), Some(&details), &mut reading);
    assert!(reading.errors.is_empty(), "{:?}", reading.errors);
    assert_eq!(form.price, Some("22.49".parse().unwrap()));
    assert_eq!(form.seller, None);
    assert_eq!(form.notes, None);
    assert_eq!(form.starting_weight_grams, "907.185".parse().unwrap());
    assert_eq!(form.empty_spool_weight_grams, Some(Decimal::from(200)));
    assert_eq!(
        edits["filament.nozzle"],
        json!({ "min": 210.0, "max": 230.0 })
    );
    assert_eq!(edits["brand"], json!(null));
}

#[test]
fn a_patch_names_each_value_it_cannot_take() {
    let patch = json!({
        "amount": { "empty_spool": null, "remaining": { "value": 1, "unit": "g" } },
        "purchase": { "purchase_date": "soon", "lot": 4 },
        "filament": { "nozzle_temperature": { "min": { "value": 250, "unit": "C" }, "max": { "value": 200, "unit": "C" } } },
        "place": null
    });
    let mut reading = Reading::default();
    patched(&patch, stored(), None, &mut reading);
    let wrong = pointers(&reading);
    for pointer in [
        "#/amount/empty_spool",
        "#/amount/remaining",
        "#/purchase/purchase_date",
        "#/purchase/lot",
        "#/filament/nozzle_temperature",
        "#/place",
    ] {
        assert!(wrong.contains(&pointer), "{pointer} in {wrong:?}");
    }
}

#[test]
fn a_patch_sets_and_clears_the_purchase() {
    let patch = json!({
        "purchase": {
            "price": null,
            "order_number": "W-1",
            "purchase_date": "2026-11-30",
            "lot": " "
        },
        "amount": { "empty_spool": { "value": 180, "unit": "g" } },
        "notes": " kept dry "
    });
    let mut reading = Reading::default();
    let (form, edits) = patched(&patch, stored(), None, &mut reading);
    assert!(reading.errors.is_empty(), "{:?}", reading.errors);
    assert!(edits.is_empty());
    assert_eq!((form.price, form.currency), (None, None));
    assert_eq!(form.order_number.as_deref(), Some("W-1"));
    assert_eq!(form.bought_on, "2026-11-30".parse().ok());
    assert_eq!(form.lot, None);
    assert_eq!(form.seller.as_deref(), Some("Shop"));
    assert_eq!(form.empty_spool_weight_grams, Some(Decimal::from(180)));
    assert_eq!(form.notes.as_deref(), Some("kept dry"));

    let cleared = json!({ "purchase": { "purchase_date": null } });
    let dated = SpoolEdit {
        bought_on: "2026-11-30".parse().ok(),
        ..stored()
    };
    let (form, _) = patched(&cleared, dated, None, &mut reading);
    assert_eq!(form.bought_on, None);
}

#[test]
fn a_patch_names_each_part_that_is_not_an_object() {
    let mut reading = Reading::default();
    let (form, edits) = patched(&json!([]), stored(), None, &mut reading);
    assert_eq!(pointers(&reading), ["#"]);
    assert_eq!(form.notes.as_deref(), Some("old"));
    assert!(edits.is_empty());

    let mut reading = Reading::default();
    let patch = json!({ "filament": null, "amount": 3, "purchase": "today" });
    patched(&patch, stored(), None, &mut reading);
    let wrong = pointers(&reading);
    for pointer in ["#/filament", "#/amount", "#/purchase"] {
        assert!(wrong.contains(&pointer), "{pointer} in {wrong:?}");
    }
}
