use filament::catalog::Range;
use filament::details::Details;
use filament::spool::BoughtAs;
use rust_decimal::Decimal;
use serde_json::json;

use super::Reading;
use super::new_spool;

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

#[test]
fn each_wrong_filament_value_is_named_at_its_pointer() {
    let mut reading = Reading::default();
    let filament = json!({
        "density": "heavy",
        "bed_temperature": { "min": "hot" },
        "diameter": { "value": -1, "unit": "mm" }
    });
    assert!(reading.filament(&filament, None).is_empty());
    let wrong = pointers(&reading);
    for pointer in [
        "#/filament/density",
        "#/filament/bed_temperature/min",
        "#/filament/diameter",
    ] {
        assert!(wrong.contains(&pointer), "{pointer} in {wrong:?}");
    }

    let mut reading = Reading::default();
    assert!(reading.filament(&json!("PLA"), None).is_empty());
    assert_eq!(pointers(&reading), ["#/filament"]);
}

#[test]
fn a_bed_range_keeps_the_end_it_does_not_name_and_a_density_is_set() {
    let mut details = Details::default();
    details.filament.bed = Some(Range {
        min: Some(55.0),
        max: Some(65.0),
    });
    let mut reading = Reading::default();
    let filament = json!({
        "bed_temperature": { "max": { "value": 70, "unit": "C" } },
        "density": { "value": 1.24, "unit": "g/cm3" }
    });
    let edits = reading.filament(&filament, Some(&details));
    assert!(reading.errors.is_empty(), "{:?}", reading.errors);
    assert_eq!(edits["filament.bed"], json!({ "min": 55.0, "max": 70.0 }));
    assert_eq!(edits["filament.density"], json!(1.24));
}

#[test]
fn a_new_spool_needs_its_color_and_a_weight_that_fits() {
    let mut reading = Reading::default();
    let form = json!({
        "filament": { "name": "Galaxy", "material": "PLA" },
        "starting": { "value": 1e30, "unit": "g" },
        "purchased_as": "spool"
    });
    assert!(new_spool(&form, &mut reading).is_none());
    let wrong = pointers(&reading);
    for pointer in ["#/filament/color", "#/starting"] {
        assert!(wrong.contains(&pointer), "{pointer} in {wrong:?}");
    }
}
