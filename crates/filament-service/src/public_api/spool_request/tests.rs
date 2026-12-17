use filament::catalog::Range;
use filament::details::Details;
use filament::spool::BoughtAs;
use filament::spool_change::SpoolEdit;
use rust_decimal::Decimal;
use serde_json::json;

use super::Reading;
use super::new_spool;
use crate::public_api::spool_patch::patched;

fn pointers(reading: &Reading) -> Vec<&str> {
    reading
        .errors
        .iter()
        .map(|error| error.pointer.as_str())
        .collect()
}

#[test]
fn a_catalog_spool_is_read_in_grams_with_its_purchase() {
    let mut reading = Reading::default();
    let form = json!({
        "color_id": "6b3c0d5e-2f1a-4c8e-9d7b-0a1e2f3c4d5e",
        "starting": { "value": 1, "unit": "kg" },
        "empty_spool": { "value": 201, "unit": "g" },
        "purchased_as": "spool",
        "price": { "amount": "24.99", "currency": "EUR" },
        "seller": " Prusa Research ",
        "purchase_date": "2026-11-30",
        "notes": "",
        "place": { "code": "R7K", "column": 2, "row": 1 }
    });
    let spool = new_spool(&form, &mut reading).expect("read");
    assert!(reading.errors.is_empty());
    assert_eq!(spool.starting_weight_grams, Decimal::from(1000));
    assert_eq!(spool.empty_spool_weight_grams, Some(Decimal::from(201)));
    assert_eq!(spool.bought_as, BoughtAs::Spool);
    assert_eq!(spool.price, Some("24.99".parse().unwrap()));
    assert_eq!(spool.currency.as_deref(), Some("EUR"));
    assert_eq!(spool.seller.as_deref(), Some("Prusa Research"));
    assert_eq!(spool.notes, None);
    assert!(spool.custom.is_none() && spool.size.is_none() && spool.place.is_none());
}

#[test]
fn a_spool_of_its_own_gets_a_size_a_brand_and_a_color_name() {
    let mut reading = Reading::default();
    let form = json!({
        "filament": {
            "name": "Galaxy",
            "material": "PLA",
            "color": { "hex": ["#112233", "#445566"] },
            "diameter": { "value": 1.75, "unit": "mm" },
            "nozzle_temperature": { "min": { "value": 410, "unit": "F" } }
        },
        "starting": { "value": 750, "unit": "g" },
        "purchased_as": "refill"
    });
    let spool = new_spool(&form, &mut reading).expect("read");
    let custom = spool.custom.expect("custom");
    assert_eq!(custom.values["brand"], json!("Unknown brand"));
    assert_eq!(custom.values["color.name"], json!("#112233"));
    assert_eq!(custom.values["color.hexes"], json!(["#112233", "#445566"]));
    assert_eq!(
        custom.values["filament.nozzle"],
        json!({ "min": 210.0, "max": null })
    );
    assert!(!custom.values.contains_key("size.diameter"));
    let size = spool.size.expect("size");
    assert_eq!(
        (size.weight, size.diameter, size.refill),
        (750.0, 1.75, true)
    );
}

#[test]
fn each_wrong_value_of_a_new_spool_is_named() {
    let mut reading = Reading::default();
    let form = json!({
        "color_id": "nope",
        "filament": { "name": "X" },
        "starting": { "value": 1, "unit": "stone" },
        "purchased_as": "box",
        "price": { "amount": 3, "currency": "eur" },
        "purchase_date": "yesterday",
        "colour": "red"
    });
    assert!(new_spool(&form, &mut reading).is_none());
    let wrong = pointers(&reading);
    for pointer in [
        "#",
        "#/colour",
        "#/starting",
        "#/purchased_as",
        "#/price/amount",
        "#/price/currency",
        "#/purchase_date",
    ] {
        assert!(wrong.contains(&pointer), "{pointer} in {wrong:?}");
    }

    let mut reading = Reading::default();
    let form = json!({
        "filament": { "brand": "Mine", "color": { "hex": [] }, "diameter": { "value": 0, "unit": "mm" } },
        "starting": { "value": 1, "unit": "kg" },
        "purchased_as": "spool"
    });
    assert!(new_spool(&form, &mut reading).is_none());
    let wrong = pointers(&reading);
    for pointer in [
        "#/filament/name",
        "#/filament/material",
        "#/filament/color/hex",
        "#/filament/diameter",
    ] {
        assert!(wrong.contains(&pointer), "{pointer} in {wrong:?}");
    }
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
