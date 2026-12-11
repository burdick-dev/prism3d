//! The catalog merged from the Open Filament Database, OpenPrintTag, SpoolmanDB and
//! FilamentColors.xyz (ADR 0016), from small copies of each.

use filament::catalog::Catalog;
use filament::catalog::Inputs;
use filament::catalog::Owned;
use filament::catalog::Query;
use filament::catalog::Source;

const RED: &str = "0f6c2f6e-0001-4000-8000-000000000001";
const JADE: &str = "0f6c2f6e-0001-4000-8000-000000000002";
const PRUSA_ORANGE: &str = "0f6c2f6e-0001-4000-8000-000000000005";
/// OpenPrintTag's own id for a Bambu Lab color the Open Filament Database lacks.
const CYAN: &str = "7a1d0c2e-0002-4000-8000-000000000002";

fn inputs() -> Inputs<'static> {
    Inputs {
        ofdb: include_bytes!("fixtures/catalog/ofdb.json"),
        openprinttag: Some(include_bytes!("fixtures/catalog/openprinttag.json")),
        spoolmandb: Some(include_bytes!("fixtures/catalog/spoolmandb.json")),
        filamentcolors: Some(include_bytes!("fixtures/catalog/filamentcolors.json")),
    }
}

fn catalog() -> Catalog {
    Catalog::from_inputs(&inputs()).expect("catalogs")
}

/// Every filament the search finds, as `(brand, name)`.
fn filaments(catalog: &Catalog, q: &str) -> Vec<(String, String)> {
    let query = Query {
        q: Some(q.to_string()),
        ..Query::default()
    };
    catalog
        .search(&query, &Owned::new())
        .filaments
        .iter()
        .map(|card| (card.brand.to_string(), card.name.to_string()))
        .collect()
}

#[test]
fn a_value_the_open_filament_database_has_wins_and_names_it() {
    let catalog = catalog();
    let filament = catalog.filament("bambu-pla-basic").expect("PLA Basic");
    // OpenPrintTag says 1.3 g/cm³ and 200–220 °C, SpoolmanDB 1.24 g/cm³ and 220 °C.
    assert_eq!(filament.density, Some(1.26));
    assert_eq!(
        filament.sources.get("density"),
        Some(Source::OpenFilamentDatabase)
    );
    let nozzle = filament.nozzle.expect("nozzle");
    assert_eq!((nozzle.min, nozzle.max), (Some(190.0), Some(230.0)));
    assert_eq!(filament.origin, Source::OpenFilamentDatabase);
}

#[test]
fn a_value_it_lacks_comes_from_the_next_catalog_that_has_it_and_names_that_one() {
    let catalog = catalog();
    let filament = catalog.filament("bambu-pla-basic").expect("PLA Basic");
    let chamber = filament.chamber.expect("chamber");
    assert_eq!((chamber.min, chamber.max), (Some(15.0), Some(35.0)));
    assert_eq!(filament.sources.get("chamber"), Some(Source::OpenPrintTag));
    let hardness = filament.shore_hardness.expect("hardness");
    assert_eq!((hardness.scale, hardness.value), ('D', 83.0));
    assert_eq!(filament.diameter_tolerance, Some(0.02));
    // Nobody has a fan speed for it.
    assert_eq!(filament.fan, None);
    assert_eq!(filament.sources.get("fan"), None);

    let (_, red) = catalog.color(RED).expect("red");
    assert_eq!(red.lab, Some([45.1, 58.2, 41.7]));
    assert_eq!(red.sources.get("lab"), Some(Source::OpenPrintTag));
    assert_eq!(red.traits, ["matte"]);
    assert_eq!(red.sources.get("traits"), Some(Source::OpenPrintTag));
    assert_eq!(red.ral.as_deref(), Some("RAL 3020"));
    assert_eq!(red.pantone.as_deref(), Some("7626 C"));
    assert_eq!(red.sources.get("pantone"), Some(Source::FilamentColors));
    // The catalog's own hex and transmission distance stay beside the measured ones.
    assert_eq!(red.hex.as_deref(), Some("#C12E1F"));
    assert_eq!(red.transmission_distance, Some(1.6));
}

#[test]
fn a_filamentcolors_swatch_is_linked_with_its_measurements_and_photos() {
    let catalog = catalog();
    let (_, red) = catalog.color(RED).expect("red");
    let measured = red.measured.as_ref().expect("measured");
    assert_eq!(measured.hex.as_deref(), Some("#C3301F"));
    assert_eq!(measured.transmission_distance, Some(1.4));
    assert_eq!(
        measured.front_photo.as_deref(),
        Some("https://filamentcolors.xyz/media/bambu-red-front.jpg")
    );
    assert_eq!(measured.url, "https://filamentcolors.xyz/swatch/101/");
}

#[test]
fn a_size_keeps_the_values_it_has_and_takes_the_ones_it_lacks() {
    let catalog = catalog();
    let (_, red) = catalog.color(RED).expect("red");
    let spool = red
        .sizes
        .iter()
        .find(|size| !size.refill)
        .expect("1 kg spool");
    // OpenPrintTag has another GTIN; the Open Filament Database's stays.
    assert_eq!(spool.barcode.as_deref(), Some("6975337030128"));
    assert_eq!(
        spool.sources.get("barcode"),
        Some(Source::OpenFilamentDatabase)
    );
    assert_eq!(spool.sku.as_deref(), Some("10200"));
    assert_eq!(spool.sources.get("sku"), Some(Source::OpenPrintTag));

    let (_, jade) = catalog.color(JADE).expect("jade");
    let weights: Vec<(f64, f64, Option<f64>)> = jade
        .sizes
        .iter()
        .filter(|size| !size.refill)
        .map(|size| (size.weight, size.diameter, size.empty_spool_weight))
        .collect();
    assert_eq!(
        weights,
        [
            (250.0, 1.75, Some(90.0)),
            (1000.0, 1.75, Some(250.0)),
            (1000.0, 2.85, None)
        ]
    );
    assert_eq!(jade.transmission_distance, Some(4.2));
    assert_eq!(
        jade.sources.get("transmission_distance"),
        Some(Source::SpoolmanDb)
    );
}

#[test]
fn a_color_the_open_filament_database_lacks_is_added_once_to_its_filament() {
    let catalog = catalog();
    let (filament, cyan) = catalog.color(CYAN).expect("cyan");
    assert_eq!(filament.id, "bambu-pla-basic");
    assert_eq!(cyan.name, "Cyan");
    assert_eq!(cyan.origin, Source::OpenPrintTag);
    assert_eq!(cyan.hex.as_deref(), Some("#0086D6"));
    // SpoolmanDB has the same color; it fills the color rather than adding another.
    assert_eq!(cyan.transmission_distance, Some(2.1));
    let names: Vec<&str> = filament
        .colors
        .iter()
        .map(|color| color.name.as_str())
        .collect();
    assert_eq!(names, ["Red", "Jade White", "Cyan", "Mint"]);
}

#[test]
fn a_shorter_name_with_a_close_hex_is_the_same_color() {
    let catalog = catalog();
    let (filament, orange) = catalog.color(PRUSA_ORANGE).expect("orange");
    // SpoolmanDB calls "Prusa Orange" just "Orange".
    assert_eq!(filament.colors.len(), 1);
    assert_eq!(orange.traits, ["glossy"]);
    assert_eq!(orange.sources.get("traits"), Some(Source::SpoolmanDb));
}

#[test]
fn a_brand_only_another_catalog_has_is_added_with_its_filament() {
    let catalog = catalog();
    assert_eq!(
        filaments(&catalog, "polymaker"),
        [("Polymaker".to_string(), "PLA".to_string())]
    );
    assert_eq!(
        filaments(&catalog, "elegoo"),
        [("Elegoo".to_string(), "PLA".to_string())]
    );
    let page = catalog.search(
        &Query {
            q: Some("charcoal".to_string()),
            ..Query::default()
        },
        &Owned::new(),
    );
    let filament = catalog.filament(page.filaments[0].id).expect("filament");
    assert_eq!(filament.origin, Source::OpenPrintTag);
    let charcoal = &filament.colors[0];
    assert_eq!(charcoal.name, "PolyTerra Charcoal");
    assert_eq!(charcoal.ral.as_deref(), Some("RAL 7021"));
    let drying = filament.drying.expect("drying");
    assert_eq!((drying.temperature, drying.hours), (Some(50.0), Some(8.0)));
    // An added color keeps its id from one build to the next, so a spool stays linked to it.
    let again = Catalog::from_inputs(&inputs()).expect("catalogs");
    assert!(again.color(&charcoal.id).is_some());
}

#[test]
fn a_color_that_names_no_product_joins_the_filament_its_name_fits_or_is_left_out() {
    let catalog = catalog();
    let filament = catalog.filament("bambu-pla-basic").expect("PLA Basic");
    assert!(filament.colors.iter().any(|color| color.name == "Mint"));
    assert!(filaments(&catalog, "nameless").is_empty());
    assert!(filaments(&catalog, "mystery").is_empty());
}

#[test]
fn resin_and_unpublished_swatches_are_left_out() {
    let catalog = catalog();
    assert!(filaments(&catalog, "resin").is_empty());
    assert!(filaments(&catalog, "pink").is_empty());
    let overview = catalog.overview();
    assert_eq!(overview.filament_count, 5);
    assert_eq!(overview.brand_count, 4);
}

#[test]
fn the_credit_names_every_catalog_the_data_came_from() {
    let catalog = catalog();
    let credit = catalog.attribution().expect("credit");
    assert!(
        credit.starts_with("Catalog data from the Open Filament Database (SimplyPrint, MIT"),
        "{credit}"
    );
    for name in [
        "OpenPrintTag",
        "SpoolmanDB",
        "FilamentColors.xyz (CC BY 4.0",
    ] {
        assert!(credit.contains(name), "{name} in {credit}");
    }

    let alone = Catalog::from_json(include_bytes!("fixtures/catalog/ofdb.json")).expect("ofdb");
    let credit = alone.attribution().expect("credit");
    assert!(!credit.contains("SpoolmanDB"), "{credit}");
}

#[test]
fn a_catalog_that_cannot_be_read_is_named() {
    let unreadable = Catalog::from_inputs(&Inputs {
        spoolmandb: Some(b"{}"),
        ..inputs()
    })
    .expect_err("unreadable");
    assert_eq!(unreadable.source, Source::SpoolmanDb);
}
