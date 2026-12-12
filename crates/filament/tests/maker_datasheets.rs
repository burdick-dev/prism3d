//! Makers' own data sheets, as burdick-dev/prism3d-filament-catalog publishes them, over the open
//! catalogs (ADR 0016, Amendment 1): a maker's sheet wins every value it has.

use filament::catalog::Catalog;
use filament::catalog::Filament;
use filament::catalog::Inputs;
use filament::catalog::Source;

const SHEETS: &[u8] = include_bytes!("fixtures/catalog/datasheets.json");

fn inputs(datasheets: Option<&'static [u8]>) -> Inputs<'static> {
    Inputs {
        ofdb: include_bytes!("fixtures/catalog/ofdb.json"),
        openprinttag: Some(include_bytes!("fixtures/catalog/openprinttag.json")),
        filamentcolors: Some(include_bytes!("fixtures/catalog/filamentcolors.json")),
        datasheets,
    }
}

fn catalog() -> Catalog {
    Catalog::from_inputs(&inputs(Some(SHEETS))).expect("catalogs")
}

fn petg(catalog: &Catalog) -> &Filament {
    catalog.filament("prusa-petg").expect("Prusament PETG")
}

#[test]
fn a_makers_sheet_wins_a_value_the_open_filament_database_has() {
    let catalog = catalog();
    let filament = petg(&catalog);
    // The Open Filament Database says 1.27 g/cm³, 240–260 °C and links its own copy of a sheet.
    assert_eq!(filament.density, Some(1.28));
    assert_eq!(
        filament.sources.get("density"),
        Some(Source::MakerDataSheet)
    );
    let nozzle = filament.nozzle.expect("nozzle");
    assert_eq!((nozzle.min, nozzle.max), (Some(230.0), Some(250.0)));
    assert_eq!(filament.sources.get("nozzle"), Some(Source::MakerDataSheet));
    assert_eq!(
        filament.data_sheet_url.as_deref(),
        Some("https://example.test/maker/prusament-petg-tds.pdf")
    );
}

#[test]
fn it_fills_values_no_open_catalog_has() {
    let catalog = catalog();
    let filament = petg(&catalog);
    let speed = filament.print_speed.expect("speed");
    assert_eq!((speed.min, speed.max), (None, Some(200.0)));
    let drying = filament.drying.expect("drying");
    assert_eq!((drying.temperature, drying.hours), (Some(65.0), Some(4.0)));
    assert_eq!(filament.min_nozzle, Some(0.25));
    assert_eq!(filament.sources.get("fan"), Some(Source::MakerDataSheet));
}

#[test]
fn a_value_the_sheet_leaves_out_keeps_its_catalog() {
    let catalog = catalog();
    let filament = petg(&catalog);
    let bed = filament.bed.expect("bed");
    assert_eq!((bed.min, bed.max), (Some(70.0), Some(90.0)));
    assert_eq!(
        filament.sources.get("bed"),
        Some(Source::OpenFilamentDatabase)
    );
}

#[test]
fn results_are_taken_one_property_and_direction_at_a_time() {
    let catalog = catalog();
    let filament = petg(&catalog);
    let results: Vec<(&str, Option<&str>, f64, Source)> = filament
        .datasheet
        .iter()
        .map(|result| {
            (
                result.property.as_str(),
                result.direction.as_deref(),
                result.value,
                result.source,
            )
        })
        .collect();
    // The sheet's tensile strength replaces the Open Filament Database's; its Vicat stays, after
    // the sheet's own results.
    assert_eq!(
        results,
        [
            ("tensile_strength", Some("XY"), 50.0, Source::MakerDataSheet),
            ("heat_deflection_045", None, 74.0, Source::MakerDataSheet),
            ("vicat_softening", None, 85.0, Source::OpenFilamentDatabase),
            ("melt_flow_rate", None, 20.0, Source::OpenFilamentDatabase),
        ]
    );
    assert_eq!(filament.datasheet[0].plus_minus, Some(1.5));
    assert_eq!(filament.datasheet[0].standard.as_deref(), Some("ISO 527"));
    assert_eq!(
        filament.sources.get("datasheet"),
        Some(Source::MakerDataSheet)
    );
}

#[test]
fn without_a_sheet_every_value_is_the_open_catalogs() {
    let catalog = Catalog::from_inputs(&inputs(None)).expect("catalogs");
    let filament = petg(&catalog);
    assert_eq!(filament.density, Some(1.27));
    assert_eq!(
        filament.sources.get("density"),
        Some(Source::OpenFilamentDatabase)
    );
    assert_eq!(filament.datasheet.len(), 3);
    assert!(
        filament
            .datasheet
            .iter()
            .all(|result| result.source == Source::OpenFilamentDatabase)
    );
    let credit = catalog.attribution().expect("credit");
    assert!(!credit.contains("data sheets"), "{credit}");
}

#[test]
fn only_results_from_printed_test_pieces_are_kept() {
    let catalog = Catalog::from_inputs(&inputs(None)).expect("catalogs");
    let properties: Vec<&str> = petg(&catalog)
        .datasheet
        .iter()
        .map(|result| result.property.as_str())
        .collect();
    // Flexural strength was measured on molded bars and impact strength does not say; melt flow is
    // the plastic's own and needs no printed piece.
    assert_eq!(
        properties,
        ["tensile_strength", "vicat_softening", "melt_flow_rate"]
    );
}

#[test]
fn a_record_for_a_filament_the_catalog_lacks_is_left_out_and_reported() {
    let catalog = catalog();
    assert_eq!(catalog.strays(), ["no-such-filament"]);
    assert!(catalog.filament("no-such-filament").is_none());
    assert_eq!(catalog.overview().filament_count, 5);
}

#[test]
fn the_credit_names_the_makers_sheets_and_where_they_are_gathered() {
    let catalog = catalog();
    let credit = catalog.attribution().expect("credit");
    assert!(
        credit.contains("makers' own technical data sheets"),
        "{credit}"
    );
    assert!(
        credit.contains("https://github.com/burdick-dev/prism3d-filament-catalog"),
        "{credit}"
    );
}

#[test]
fn a_sheet_file_that_cannot_be_read_is_named() {
    let unreadable = Catalog::from_inputs(&inputs(Some(b"not json"))).expect_err("unreadable");
    assert_eq!(unreadable.source, Source::MakerDataSheet);
}
