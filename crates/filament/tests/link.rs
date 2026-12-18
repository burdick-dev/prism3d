//! Linking a custom spool to the catalog (#123): which catalog color a custom spool is, by the
//! rules the catalog build matches by, which of its values differ from the catalog's, and which
//! it keeps as its own once linked.

use filament::catalog::Catalog;
use filament::catalog::Named;
use filament::details::Details;
use filament::details::Edits;
use filament::details::SizeDetails;
use filament::details::differences;
use filament::details::kept;
use serde_json::Value;
use serde_json::json;

/// Bambu Lab PLA Basic in Red, `#C12E1F`.
const RED: &str = "0f6c2f6e-0001-4000-8000-000000000001";
/// Prusament PETG in Prusa Orange, with data sheet results.
const ORANGE: &str = "0f6c2f6e-0001-4000-8000-000000000005";

fn catalog() -> Catalog {
    Catalog::open(test_support::catalog())
        .expect("readable")
        .expect("a catalog")
}

fn named<'a>(brand: &'a str, product: &'a str, color: &'a str, hex: &'a str) -> Named<'a> {
    Named {
        brand,
        material: "PLA",
        product,
        color,
        hex: Some(hex),
    }
}

fn copy(id: &str) -> Details {
    let (filament, color) = catalog().color(id).expect("query").expect("a color");
    Details::copy(&filament, &color, SizeDetails::default(), None)
}

/// `details` with `edits` made, as a spool shows it.
fn with(details: &Details, edits: Value) -> Details {
    let edits: Edits = serde_json::from_value(edits).expect("edits");
    details.effective(&edits).expect("fits").details
}

#[test]
fn a_custom_spool_matches_the_catalog_color_with_its_words() {
    let catalog = catalog();
    let found = |spool| catalog.matching_color(spool).expect("query");
    let red = Some(RED.to_string());
    assert_eq!(
        found(named("Bambu Lab", "PLA Basic", "Red", "#4A4A4A")),
        red,
        "the same words match whatever the hex"
    );
    assert_eq!(
        found(named("bambu-lab", "Basic", "red", "#000000")),
        red,
        "case, punctuation and word order are ignored, and the material counts as a word"
    );
    assert_eq!(
        found(named("Polymaker", "PLA Basic", "Red", "#C12E1F")),
        None
    );
    assert_eq!(
        found(named("Bambu Lab", "PLA Basic", "Orange", "#C12E1F")),
        None
    );
    assert_eq!(found(named("", "PLA Basic", "Red", "#C12E1F")), None);
}

#[test]
fn words_that_only_hold_the_catalogs_match_when_the_hexes_are_close() {
    let catalog = catalog();
    let found = |spool| catalog.matching_color(spool).expect("query");
    assert_eq!(
        found(named("Bambu Lab", "PLA Basic Glossy", "Red", "#C42F22")),
        Some(RED.to_string())
    );
    assert_eq!(
        found(named("Bambu Lab", "PLA Basic Glossy", "Red", "#4A4A4A")),
        None
    );
    let no_hex = Named {
        hex: None,
        ..named("Bambu Lab", "PLA Basic Glossy", "Red", "")
    };
    assert_eq!(found(no_hex), None);
}

#[test]
fn only_values_both_have_and_that_differ_are_differences() {
    let catalog = copy(RED);
    let spool = with(
        &catalog,
        json!({
            "filament.bed": { "min": 60.0, "max": 60.0 },
            "color.transmission_distance": null,
            "filament.max_flow": 21.0,
            "color.hex": "#4A4A4A",
        }),
    );
    let keys: Vec<(String, Value, Value)> = differences(&spool, &catalog)
        .into_iter()
        .map(|difference| (difference.key, difference.spool, difference.catalog))
        .collect();
    assert_eq!(
        keys,
        [
            (
                "filament.bed".to_string(),
                json!({ "min": 60.0, "max": 60.0 }),
                json!({ "min": 35.0, "max": 45.0 })
            ),
            ("color.hex".to_string(), json!("#4A4A4A"), json!("#C12E1F")),
        ],
        "the max flow only the spool has and the TD only the catalog has are not listed"
    );
}

#[test]
fn a_linked_spool_keeps_what_was_chosen_and_what_only_it_has() {
    let catalog = copy(RED);
    let spool = with(
        &catalog,
        json!({
            "filament.bed": { "min": 60.0, "max": 60.0 },
            "color.hex": "#4A4A4A",
            "filament.max_flow": 21.0,
            "color.transmission_distance": null,
        }),
    );
    let edits = kept(&spool, &catalog, |difference| difference.key == "color.hex");
    assert_eq!(
        serde_json::to_value(&edits).expect("json"),
        json!({ "color.hex": "#4A4A4A", "filament.max_flow": 21.0 })
    );
    let linked = catalog.effective(&edits).expect("fits").details;
    assert_eq!(linked.color.hex.as_deref(), Some("#4A4A4A"));
    assert_eq!(linked.filament.bed, catalog.filament.bed);
    assert_eq!(linked.color.transmission_distance, Some(1.6));
}

#[test]
fn data_sheet_results_differ_and_are_kept_as_edits_give_them() {
    let catalog = copy(ORANGE);
    let spool = with(
        &catalog,
        json!({
            "datasheet.tensile_strength.XY": { "value": 48.0, "unit": "MPa" },
            "datasheet.impact_strength.-": { "value": 4.2, "unit": "kJ/m2" },
        }),
    );
    let found = differences(&spool, &catalog);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].key, "datasheet.tensile_strength.XY");
    assert_eq!(found[0].catalog["value"], 50.0);
    let edits = kept(&spool, &catalog, |_| true);
    let linked = catalog.effective(&edits).expect("fits").details;
    let tensile = linked
        .filament
        .datasheet
        .iter()
        .find(|result| result.property == "tensile_strength")
        .expect("tensile");
    assert_eq!(tensile.amount.value, Some(48.0));
    assert!(
        linked
            .filament
            .datasheet
            .iter()
            .any(|result| result.property == "impact_strength")
    );
}
