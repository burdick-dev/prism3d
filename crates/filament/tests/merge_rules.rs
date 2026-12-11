//! How the merged catalog matches and fills colors when the other catalogs disagree or repeat
//! themselves (ADR 0016), from small catalogs written out in each test.

use filament::catalog::Catalog;
use filament::catalog::Color;
use filament::catalog::Filament;
use filament::catalog::Inputs;
use filament::catalog::Owned;
use filament::catalog::Query;
use filament::catalog::Source;

const OFDB: &[u8] = include_bytes!("fixtures/catalog/ofdb.json");

fn build(
    openprinttag: Option<&str>,
    spoolmandb: Option<&str>,
    filamentcolors: Option<&str>,
) -> Catalog {
    Catalog::from_inputs(&Inputs {
        ofdb: OFDB,
        openprinttag: openprinttag.map(str::as_bytes),
        spoolmandb: spoolmandb.map(str::as_bytes),
        filamentcolors: filamentcolors.map(str::as_bytes),
    })
    .expect("catalogs")
}

/// The one filament the search finds.
fn found<'a>(catalog: &'a Catalog, q: &str) -> &'a Filament {
    let query = Query {
        q: Some(q.to_string()),
        ..Query::default()
    };
    let page = catalog.search(&query, &Owned::new());
    assert_eq!(page.filaments.len(), 1, "one filament for {q}");
    catalog.filament(page.filaments[0].id).expect("filament")
}

fn only_color(filament: &Filament) -> &Color {
    assert_eq!(filament.colors.len(), 1, "{:?}", filament.colors);
    &filament.colors[0]
}

const SKY_SWATCH: &str = r#"{"swatches": [{"id": 103, "manufacturer": {"name": "Elegoo"},
    "color_name": "Sky Blue", "filament_type": {"name": "PLA"}, "hex_color": "7EC8E3",
    "td": 3.1, "published": true}]}"#;

const SKY_TAG: &str = r##"{"brands": [{"slug": "elegoo", "name": "Elegoo"}],
    "materials": [{"uuid": "7a1d0c2e-0003-4000-8000-000000000001", "slug": "elegoo-pla-sky-blue",
    "brand": {"slug": "elegoo"}, "name": "PLA Sky Blue", "class": "FFF", "type": "PLA",
    "primary_color": {"color_rgba": "#7ec8e4ff"}, "properties": {}}], "packages": []}"##;

#[test]
fn a_spool_saved_with_one_catalogs_id_keeps_its_color_once_a_winning_catalog_has_it() {
    let before = build(None, None, Some(SKY_SWATCH));
    let saved = only_color(found(&before, "sky")).id.clone();

    let after = build(Some(SKY_TAG), None, Some(SKY_SWATCH));
    let (filament, color) = after
        .color(&saved)
        .expect("the saved id still finds the color");
    assert_eq!(color.name, "Sky Blue");
    assert_eq!(color.origin, Source::OpenPrintTag);
    let measured = color
        .measured
        .as_ref()
        .expect("the swatch still measures it");
    assert_eq!(measured.transmission_distance, Some(3.1));
    assert_eq!(filament.colors.len(), 1);
}

#[test]
fn another_catalogs_record_cannot_take_an_id_a_color_already_has() {
    // An OpenPrintTag record that carries the Open Filament Database's id for Red, but is
    // another color.
    let tag = r##"{"brands": [{"slug": "acme", "name": "Acme"}],
        "materials": [{"uuid": "0f6c2f6e-0001-4000-8000-000000000001", "slug": "acme-pla-teal",
        "brand": {"slug": "acme"}, "name": "PLA Teal", "class": "FFF", "type": "PLA",
        "primary_color": {"color_rgba": "#008080ff"}, "properties": {}}], "packages": []}"##;
    let catalog = build(Some(tag), None, None);
    let (filament, color) = catalog
        .color("0f6c2f6e-0001-4000-8000-000000000001")
        .expect("red");
    assert_eq!(
        (filament.brand.name.as_str(), color.name.as_str()),
        ("Bambu Lab", "Red")
    );
}

const ACME_RED_NO_HEX: &str = r#"{"brands": [{"slug": "acme", "name": "Acme"}],
    "materials": [{"slug": "acme-pla-red", "brand": {"slug": "acme"}, "name": "PLA Red",
    "class": "FFF", "type": "PLA", "properties": {}}], "packages": []}"#;

#[test]
fn a_hex_one_catalog_gives_lets_a_later_catalogs_near_name_match() {
    let spoolman = r#"[{"id": "acme_red", "manufacturer": "Acme", "name": "Red",
        "material": "PLA", "color_hex": "ff0000"}]"#;
    let swatch = r#"{"swatches": [{"id": 7, "manufacturer": {"name": "Acme"},
        "color_name": "Bright Red", "filament_type": {"name": "PLA"}, "hex_color": "FF0001",
        "td": 2.0, "published": true}]}"#;
    let catalog = build(Some(ACME_RED_NO_HEX), Some(spoolman), Some(swatch));
    let red = only_color(found(&catalog, "acme"));
    assert_eq!(red.hex.as_deref(), Some("#FF0000"));
    assert_eq!(red.sources.get("hex"), Some(Source::SpoolmanDb));
    assert!(red.measured.is_some());
}

#[test]
fn a_diameter_in_a_color_name_does_not_make_it_another_color() {
    let spoolman = r#"[{"id": "acme_red", "manufacturer": "Acme", "name": "Red 1.75mm",
        "material": "PLA", "transmission_distance": 1.2}]"#;
    let catalog = build(Some(ACME_RED_NO_HEX), Some(spoolman), None);
    let red = only_color(found(&catalog, "acme"));
    assert_eq!(red.transmission_distance, Some(1.2));
}

#[test]
fn a_number_in_a_color_name_that_only_looks_like_a_diameter_keeps_its_colors_apart() {
    let spoolman = r#"[
        {"id": "acme_red_11", "manufacturer": "Acme", "name": "Red 11.75", "material": "PLA"},
        {"id": "acme_red_1175", "manufacturer": "Acme", "name": "Red 1175", "material": "PLA"}
    ]"#;
    let catalog = build(None, Some(spoolman), None);
    let names: Vec<&str> = found(&catalog, "acme")
        .colors
        .iter()
        .map(|color| color.name.as_str())
        .collect();
    assert_eq!(names.len(), 2, "{names:?}");
}

#[test]
fn a_multicolor_filament_lists_its_primary_color_first() {
    let tag = r##"{"brands": [{"slug": "acme", "name": "Acme"}],
        "materials": [{"slug": "acme-pla-dual", "brand": {"slug": "acme"}, "name": "PLA Dual",
        "class": "FFF", "type": "PLA", "primary_color": {"color_rgba": "#ff0000ff"},
        "secondary_colors": [{"color_rgba": "#0000ffff"}], "properties": {}}], "packages": []}"##;
    let catalog = build(Some(tag), None, None);
    let dual = only_color(found(&catalog, "acme"));
    assert_eq!(dual.hex.as_deref(), Some("#FF0000"));
    assert_eq!(dual.hexes, ["#FF0000", "#0000FF"]);
}

#[test]
fn a_later_row_of_the_same_color_fills_what_the_first_lacked() {
    let spoolman = r#"[
        {"id": "acme_teal_250", "manufacturer": "Acme", "name": "Teal", "material": "PLA",
         "weight": 250, "diameter": 1.75},
        {"id": "acme_teal_1000", "manufacturer": "Acme", "name": "Teal", "material": "PLA",
         "density": 1.24, "transmission_distance": 4.2, "weight": 1000, "diameter": 1.75}
    ]"#;
    let catalog = build(None, Some(spoolman), None);
    let filament = found(&catalog, "acme");
    assert_eq!(filament.density, Some(1.24));
    let teal = only_color(filament);
    assert_eq!(teal.transmission_distance, Some(4.2));
    let weights: Vec<f64> = teal.sizes.iter().map(|size| size.weight).collect();
    assert_eq!(weights, [250.0, 1000.0]);
}

#[test]
fn a_filaments_sizes_take_the_winning_catalogs_value_whatever_order_its_colors_come_in() {
    // Jade White comes before Red here. Its 1 kg spool's empty weight is SpoolmanDB's; Red's is the
    // Open Filament Database's, which wins.
    let mut ofdb: serde_json::Value = serde_json::from_slice(OFDB).expect("ofdb");
    let variants = ofdb["variants"].as_array_mut().expect("variants");
    variants.swap(0, 1);
    for size in ofdb["sizes"].as_array_mut().expect("sizes") {
        if size["id"] == "red-1kg" {
            size["empty_spool_weight"] = 193.into();
        }
    }
    let ofdb = serde_json::to_vec(&ofdb).expect("ofdb");
    let spoolman = r#"[{"id": "jade", "manufacturer": "Bambu Lab", "name": "Basic Jade White",
        "material": "PLA", "weight": 1000, "spool_weight": 300, "diameter": 1.75,
        "color_hex": "ffffff"}]"#;
    let catalog = Catalog::from_inputs(&Inputs {
        ofdb: &ofdb,
        openprinttag: None,
        spoolmandb: Some(spoolman.as_bytes()),
        filamentcolors: None,
    })
    .expect("catalogs");
    let filament = catalog.filament("bambu-pla-basic").expect("PLA Basic");
    assert_eq!(filament.colors[0].name, "Jade White");
    let spool = filament
        .sizes
        .iter()
        .find(|size| size.weight == 1000.0 && size.diameter == 1.75 && !size.refill)
        .expect("1 kg spool");
    assert_eq!(spool.empty_spool_weight, Some(193.0));
    assert_eq!(
        spool.sources.get("empty_spool_weight"),
        Some(Source::OpenFilamentDatabase)
    );
}
