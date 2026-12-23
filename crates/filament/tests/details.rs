//! A spool's copy of its catalog color, and its values with the ones edited on it (#123, custom
//! spools): what is copied and what is not, the size a spool is, and how edits win.

use filament::catalog::Catalog;
use filament::catalog::Color;
use filament::catalog::Filament;
use filament::catalog::Made;
use filament::details::Details;
use filament::details::Edits;
use filament::details::SCHEMA;
use filament::details::SizeDetails;
use filament::details::SizeKey;
use filament::details::changed;
use filament::details::guess_size;
use serde_json::Value;
use serde_json::json;

/// Bambu Lab PLA Basic in Red: sold as a 1 kg spool with a 250 g empty spool, and as a refill.
const RED: &str = "0f6c2f6e-0001-4000-8000-000000000001";
/// OpenPrintTag's id for Red.
const RED_ALIAS: &str = "7a1d0c2e-0002-4000-8000-000000000001";
/// Prusament PETG in Prusa Orange, with data sheet results.
const ORANGE: &str = "0f6c2f6e-0001-4000-8000-000000000005";
/// Bambu Lab PLA Silk+ in Gold: one size, one diameter.
const GOLD: &str = "0f6c2f6e-0001-4000-8000-000000000003";

/// A data sheet result as `(property, direction, value, source)`.
type Listed<'a> = (&'a str, Option<&'a str>, Option<f64>, Option<&'a str>);

fn catalog() -> Catalog {
    Catalog::open(test_support::catalog())
        .expect("readable")
        .expect("a catalog")
}

fn color(catalog: &Catalog, id: &str) -> (Filament, Color) {
    catalog.color(id).expect("query").expect("in the catalog")
}

fn copy(id: &str) -> Details {
    let catalog = catalog();
    let (filament, color) = color(&catalog, id);
    Details::copy(&filament, &color, SizeDetails::default(), Some("7"))
}

fn edits(value: Value) -> Edits {
    serde_json::from_value(value).expect("edits")
}

#[test]
fn a_copy_holds_what_the_catalog_has_for_the_color_and_its_filament() {
    let red = copy(RED);
    assert_eq!(red.schema, SCHEMA);
    assert_eq!(red.catalog_version.as_deref(), Some("7"));
    assert_eq!(red.brand, "Bambu Lab");
    assert_eq!(red.filament.id.as_deref(), Some("bambu-pla-basic"));
    assert_eq!(red.filament.name, "PLA Basic");
    assert_eq!(red.filament.diameters, [1.75, 2.85]);
    assert_eq!(red.filament.nozzle.and_then(|range| range.max), Some(230.0));
    assert_eq!(red.color.name, "Red");
    assert_eq!(red.color.hex.as_deref(), Some("#C12E1F"));
    assert_eq!(red.color.lab, Some([45.1, 58.2, 41.7]));
    assert_eq!(red.color.ral.as_deref(), Some("RAL 3020"));
    assert_eq!(
        red.color.sources.get("hex").map(String::as_str),
        Some("ofdb")
    );
    assert_eq!(red.sizes.len(), 2);
    assert_eq!(red.sizes[0].empty_spool_weight, Some(250.0));
    assert_eq!(red.sizes[0].sku.as_deref(), Some("10200"));
}

#[test]
fn a_copy_leaves_out_links_and_photos() {
    let text = serde_json::to_string(&copy(RED)).expect("json");
    for left_out in [
        "https://",
        "stores",
        "photo",
        "data_sheet_url",
        "safety_sheet_url",
    ] {
        assert!(!text.contains(left_out), "{left_out} in {text}");
    }
}

#[test]
fn a_copy_keeps_the_data_sheet_results_with_the_catalog_each_came_from() {
    let orange = copy(ORANGE);
    let results: Vec<Listed<'_>> = orange
        .filament
        .datasheet
        .iter()
        .map(|m| {
            let source = m.source.as_deref();
            (
                m.property.as_str(),
                m.direction.as_deref(),
                m.amount.value,
                source,
            )
        })
        .collect();
    assert_eq!(
        results,
        [
            ("tensile_strength", Some("XY"), Some(50.0), Some("maker")),
            ("heat_deflection_045", None, Some(74.0), Some("maker")),
            ("vicat_softening", None, Some(85.0), Some("ofdb")),
            ("melt_flow_rate", None, Some(20.0), Some("ofdb")),
            ("tensile_modulus", Some("XY"), None, Some("maker")),
            ("flexural_strength", None, Some(68.0), Some("maker")),
        ]
    );
}

#[test]
fn a_copy_lists_its_entry_as_the_catalog_does() {
    let catalog = catalog();
    for id in [RED, RED_ALIAS, ORANGE, GOLD] {
        let (filament, color) = color(&catalog, id);
        let copy = Details::copy(&filament, &color, SizeDetails::default(), None);
        let entry = catalog.entry(id).expect("query").expect("entry");
        assert_eq!(copy.entry(), entry, "{id}");
    }
}

#[test]
fn a_copys_credit_names_only_the_catalogs_its_values_came_from() {
    let catalog = catalog();
    let gold = copy(GOLD);
    let credit = catalog
        .credit(&gold.sources())
        .expect("query")
        .expect("credit");
    assert_eq!(
        credit,
        "Catalog data from the Open Filament Database (SimplyPrint, MIT, \
         https://openfilamentdatabase.org). Each value names the catalog it came from. Wrong \
         color or setting? Correct it at that catalog."
    );
    let red = catalog
        .credit(&copy(RED).sources())
        .expect("query")
        .expect("credit");
    assert_eq!(
        red,
        "Catalog data from the Open Filament Database (SimplyPrint, MIT, \
         https://openfilamentdatabase.org) and OpenPrintTag (Prusa Research, MIT, \
         https://openprinttag.org). Each value names the catalog it came from. Wrong color or \
         setting? Correct it at that catalog."
    );
}

#[test]
fn a_copy_reads_back_as_it_was_written_and_an_older_one_still_reads() {
    let red = copy(RED);
    let text = serde_json::to_string(&red).expect("json");
    let read: Details = serde_json::from_str(&text).expect("reads");
    assert_eq!(read, red);
    let older: Details =
        serde_json::from_value(json!({ "schema": 1, "brand": "Bambu Lab" })).expect("reads");
    assert_eq!(older.brand, "Bambu Lab");
    assert_eq!(older.color.hex, None);
    // A result copied before results had ranges and said how their pieces were made.
    let result = json!({ "property": "tensile_strength", "value": 50.0, "unit": "MPa" });
    let older: Details =
        serde_json::from_value(json!({ "schema": 1, "filament": { "datasheet": [result] } }))
            .expect("reads");
    let result = &older.filament.datasheet[0];
    assert_eq!(
        (result.amount.value, result.amount.low, result.amount.high),
        (Some(50.0), None, None)
    );
    assert!(!result.amount.approximate);
    assert_eq!(result.amount.made, None);
}

#[test]
fn a_data_sheet_result_can_be_given_as_a_range_or_a_bound() {
    let orange = copy(ORANGE);
    let edited = edits(json!({
        "datasheet.tensile_strength.XY": { "low": 48.0, "high": 52.0, "unit": "MPa", "made": "moulded" },
        "datasheet.vicat_softening.-": { "low": 80.0, "unit": "°C", "approximate": true },
    }));
    let shown = orange.effective(&edited).expect("fits").details;
    let found = |property: &str| {
        shown
            .filament
            .datasheet
            .iter()
            .find(|result| result.property == property)
            .cloned()
            .expect("result")
    };
    let tensile = found("tensile_strength");
    assert_eq!(
        (
            tensile.amount.value,
            tensile.amount.low,
            tensile.amount.high
        ),
        (None, Some(48.0), Some(52.0))
    );
    assert_eq!(tensile.amount.made, Some(Made::Moulded));
    let vicat = found("vicat_softening");
    assert_eq!((vicat.amount.low, vicat.amount.high), (Some(80.0), None));
    assert!(vicat.amount.approximate);
}

#[test]
fn without_edits_a_spool_shows_its_copy_and_nothing_is_its_own() {
    let red = copy(RED);
    let shown = red.effective(&Edits::new()).expect("fits");
    assert_eq!(shown.details, red);
    assert!(shown.yours.is_empty());
}

#[test]
fn an_edit_wins_over_the_copy_and_is_the_spools_own() {
    let red = copy(RED);
    let edited = edits(json!({
        "color.hex": "#4A4A4A",
        "filament.bed": { "min": 50.0, "max": 60.0 },
        "size.empty_spool_weight": 165.0,
        "color.transmission_distance": null,
    }));
    let shown = red.effective(&edited).expect("fits");
    assert_eq!(shown.details.color.hex.as_deref(), Some("#4A4A4A"));
    assert_eq!(
        shown.details.filament.bed.and_then(|bed| bed.min),
        Some(50.0)
    );
    assert_eq!(shown.details.size.empty_spool_weight, Some(165.0));
    assert_eq!(shown.details.color.transmission_distance, None);
    assert_eq!(shown.details.color.name, "Red");
    let yours: Vec<&str> = shown.yours.iter().map(String::as_str).collect();
    assert_eq!(
        yours,
        [
            "color.hex",
            "color.transmission_distance",
            "filament.bed",
            "size.empty_spool_weight"
        ]
    );
}

#[test]
fn an_edit_of_a_value_a_spool_has_not_or_cannot_hold_is_refused() {
    let red = copy(RED);
    for refused in [
        json!({ "color.id": "another" }),
        json!({ "catalog_version": "8" }),
        json!({ "color.hex": 12 }),
        json!({ "brand": null }),
        json!({ "datasheet.tensile_strength.sideways": { "value": 1.0, "unit": "MPa" } }),
        json!({ "datasheet.tensile_strength.XY": { "value": "strong" } }),
        json!({ "datasheet.tensile_strength.XY": { "unit": "MPa" } }),
        json!({ "datasheet.tensile_strength.XY": { "value": 1.0, "unit": "MPa", "made": "extruded" } }),
        json!({ "datasheet.tensile_strength.XY": { "low": 55.0, "high": 48.0, "unit": "MPa" } }),
    ] {
        assert!(red.effective(&edits(refused.clone())).is_err(), "{refused}");
    }
}

#[test]
fn a_data_sheet_result_can_be_changed_added_or_left_out() {
    let orange = copy(ORANGE);
    let edited = edits(json!({
        "datasheet.tensile_strength.XY": { "value": 52.0, "unit": "MPa" },
        "datasheet.tensile_strength.Z": { "value": 30.0, "unit": "MPa", "standard": "ISO 527" },
        "datasheet.vicat_softening.-": null,
    }));
    let shown = orange.effective(&edited).expect("fits").details;
    let results: Vec<Listed<'_>> = shown
        .filament
        .datasheet
        .iter()
        .map(|m| {
            (
                m.property.as_str(),
                m.direction.as_deref(),
                m.amount.value,
                m.source.as_deref(),
            )
        })
        .collect();
    assert_eq!(
        results,
        [
            ("tensile_strength", Some("XY"), Some(52.0), None),
            ("heat_deflection_045", None, Some(74.0), Some("maker")),
            ("melt_flow_rate", None, Some(20.0), Some("ofdb")),
            ("tensile_modulus", Some("XY"), None, Some("maker")),
            ("flexural_strength", None, Some(68.0), Some("maker")),
            ("tensile_strength", Some("Z"), Some(30.0), None),
        ]
    );
}

#[test]
fn the_size_chosen_is_taken_from_the_catalog_or_kept_as_chosen() {
    let catalog = catalog();
    let (filament, red) = color(&catalog, RED);
    let refill = SizeKey {
        weight: 1000.0,
        diameter: 1.75,
        refill: true,
    };
    let size = guess_size(&filament, &red, Some(refill), 1000.0, false);
    assert_eq!((size.refill, size.empty_spool_weight), (Some(true), None));
    let unsold = SizeKey {
        weight: 500.0,
        diameter: 2.85,
        refill: false,
    };
    let size = guess_size(&filament, &red, Some(unsold), 1000.0, false);
    assert_eq!(size.key(), Some(unsold));
    assert_eq!(size.sources.len(), 0);
}

#[test]
fn a_spools_size_is_guessed_from_its_weight_and_how_it_was_bought() {
    let catalog = catalog();
    let (filament, red) = color(&catalog, RED);
    let spool = guess_size(&filament, &red, None, 1000.0, false);
    assert_eq!(spool.empty_spool_weight, Some(250.0));
    assert_eq!(spool.refill, Some(false));
    let refill = guess_size(&filament, &red, None, 1000.0, true);
    assert_eq!(refill.refill, Some(true));
    // No size weighs 750 g, Red has two, and PLA Basic comes in two diameters.
    assert_eq!(
        guess_size(&filament, &red, None, 750.0, false),
        SizeDetails::default()
    );
    let (silk, gold) = color(&catalog, GOLD);
    let only = guess_size(&silk, &gold, None, 750.0, true);
    assert_eq!(
        only.key(),
        Some(SizeKey {
            weight: 1000.0,
            diameter: 1.75,
            refill: false
        })
    );
    let no_sizes = Color {
        sizes: Vec::new(),
        ..gold
    };
    let diameter = guess_size(&silk, &no_sizes, None, 750.0, true);
    assert_eq!((diameter.diameter, diameter.weight), (Some(1.75), None));
}

#[test]
fn changes_between_copies_are_named_by_their_fields() {
    let red = copy(RED);
    assert!(changed(&red, &red).is_empty());
    let mut newer = red.clone();
    newer.catalog_version = Some("8".into());
    assert!(
        changed(&red, &newer).is_empty(),
        "the version alone is no change"
    );
    newer.color.hex = Some("#C02E1F".into());
    newer.filament.datasheet.clear();
    newer.color.sources.insert("pantone".into(), "ofdb".into());
    assert_eq!(changed(&red, &newer), ["color.hex", "sources"]);
    let mut discontinued = red.clone();
    discontinued.color.discontinued = true;
    assert_eq!(changed(&red, &discontinued), ["other"]);
    discontinued.color.hex = Some("#C02E1F".into());
    assert_eq!(
        changed(&red, &discontinued),
        ["color.hex", "other"],
        "a change outside the named fields is named beside them"
    );
}
