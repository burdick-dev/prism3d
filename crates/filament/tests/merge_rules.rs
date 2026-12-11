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

fn build(openprinttag: Option<&str>, filamentcolors: Option<&str>) -> Catalog {
    Catalog::from_inputs(&Inputs {
        ofdb: OFDB,
        openprinttag: openprinttag.map(str::as_bytes),
        filamentcolors: filamentcolors.map(str::as_bytes),
        datasheets: None,
    })
    .expect("catalogs")
}

/// OpenPrintTag materials of Acme's, each `(slug, name, hex)`.
fn acme_tags(materials: &[(&str, &str, Option<&str>)]) -> String {
    let materials: Vec<String> = materials
        .iter()
        .map(|(slug, name, hex)| {
            let color = hex.map_or(String::new(), |hex| {
                format!(r#""primary_color": {{"color_rgba": "{hex}"}},"#)
            });
            format!(
                r#"{{"slug": "{slug}", "brand": {{"slug": "acme"}}, "name": "{name}",
                "class": "FFF", "type": "PLA", {color} "properties": {{}}}}"#
            )
        })
        .collect();
    format!(
        r#"{{"brands": [{{"slug": "acme", "name": "Acme"}}], "materials": [{}], "packages": []}}"#,
        materials.join(",")
    )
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
    let before = build(None, Some(SKY_SWATCH));
    let saved = only_color(found(&before, "sky")).id.clone();

    let after = build(Some(SKY_TAG), Some(SKY_SWATCH));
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
    let catalog = build(Some(tag), None);
    let (filament, color) = catalog
        .color("0f6c2f6e-0001-4000-8000-000000000001")
        .expect("red");
    assert_eq!(
        (filament.brand.name.as_str(), color.name.as_str()),
        ("Bambu Lab", "Red")
    );
}

#[test]
fn a_hex_one_record_gives_lets_a_later_catalogs_near_name_match() {
    // Acme's red is added without a hex; a second record of it gives one.
    let tag = acme_tags(&[
        ("acme-pla-red", "PLA Red", None),
        ("acme-pla-red-again", "PLA Red", Some("#ff0000ff")),
    ]);
    let swatch = r#"{"swatches": [{"id": 7, "manufacturer": {"name": "Acme"},
        "color_name": "Bright Red", "filament_type": {"name": "PLA"}, "hex_color": "FF0001",
        "td": 2.0, "published": true}]}"#;
    let catalog = build(Some(&tag), Some(swatch));
    let red = only_color(found(&catalog, "acme"));
    assert_eq!(red.hex.as_deref(), Some("#FF0000"));
    assert_eq!(red.sources.get("hex"), Some(Source::OpenPrintTag));
    assert!(red.measured.is_some());
}

#[test]
fn a_diameter_in_a_color_name_does_not_make_it_another_color() {
    let tag = acme_tags(&[("acme-pla-red", "PLA Red", Some("#ff0000ff"))]);
    let swatch = r#"{"swatches": [{"id": 8, "manufacturer": {"name": "Acme"},
        "color_name": "Red 1.75mm", "filament_type": {"name": "PLA"}, "td": 1.2,
        "published": true}]}"#;
    let catalog = build(Some(&tag), Some(swatch));
    let red = only_color(found(&catalog, "acme"));
    let measured = red.measured.as_ref().expect("the swatch measures it");
    assert_eq!(measured.transmission_distance, Some(1.2));
}

#[test]
fn a_number_in_a_color_name_that_only_looks_like_a_diameter_keeps_its_colors_apart() {
    let tag = acme_tags(&[
        ("acme-pla-red-11", "PLA Red 11.75", None),
        ("acme-pla-red-1175", "PLA Red 1175", None),
    ]);
    let catalog = build(Some(&tag), None);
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
    let catalog = build(Some(tag), None);
    let dual = only_color(found(&catalog, "acme"));
    assert_eq!(dual.hex.as_deref(), Some("#FF0000"));
    assert_eq!(dual.hexes, ["#FF0000", "#0000FF"]);
}
