//! The catalogue built from a small Open Filament Database snapshot.

use filament::catalogue::Catalogue;
use filament::catalogue::Family;
use filament::catalogue::Owned;
use filament::catalogue::Query;
use filament::catalogue::StoreLink;

/// Colour ids in the fixture.
const BASIC_RED: &str = "0f6c2f6e-0001-4000-8000-000000000001";
const BASIC_JADE: &str = "0f6c2f6e-0001-4000-8000-000000000002";
const PETG_ORANGE: &str = "0f6c2f6e-0001-4000-8000-000000000005";

fn catalogue() -> Catalogue {
    Catalogue::from_json(include_bytes!("fixtures/ofd.json")).expect("snapshot")
}

fn ids(catalogue: &Catalogue, query: &Query) -> Vec<String> {
    let page = catalogue.search(query, &Owned::new());
    page.filaments
        .iter()
        .map(|card| card.id.to_string())
        .collect()
}

#[test]
fn the_overview_counts_what_can_be_shown_and_carries_the_credit() {
    let catalogue = catalogue();
    let overview = catalogue.overview();
    assert_eq!(overview.version, Some("2026.12.10"));
    assert!(
        overview
            .attribution
            .expect("credit")
            .starts_with("Filament data from the Open Filament Database")
    );
    // The filament whose brand is missing cannot be shown, and a brand with no filaments is
    // not one the catalogue offers.
    assert_eq!(overview.filament_count, 3);
    assert_eq!(overview.brand_count, 2);
    let materials: Vec<(&str, usize)> = overview
        .materials
        .iter()
        .map(|facet| (facet.name.as_str(), facet.count))
        .collect();
    assert_eq!(materials, [("PLA", 2), ("PETG", 1)]);
    let brands: Vec<(&str, &str, usize)> = overview
        .brands
        .iter()
        .map(|facet| (facet.id.as_str(), facet.name.as_str(), facet.count))
        .collect();
    assert_eq!(
        brands,
        [
            ("brand-bambu", "Bambu Lab", 2),
            ("brand-prusa", "Prusament", 1)
        ]
    );
    assert_eq!(overview.colours.first(), Some(&Family::Red));
}

#[test]
fn every_filament_is_listed_by_brand_then_name() {
    let catalogue = catalogue();
    let page = catalogue.search(&Query::default(), &Owned::new());
    assert_eq!(page.total, 3);
    assert_eq!(
        ids(&catalogue, &Query::default()),
        ["bambu-pla-basic", "bambu-pla-silk", "prusa-petg"]
    );
    let card = &page.filaments[0];
    assert_eq!(
        (card.brand, card.name, card.material),
        ("Bambu Lab", "PLA Basic", "PLA")
    );
    assert_eq!(card.diameters, [1.75, 2.85]);
    assert_eq!(card.colour_count, 2);
    assert_eq!(card.swatches, ["#C12E1F", "#FFFFFF"]);
    let drying = card.drying.expect("drying");
    assert_eq!((drying.temperature, drying.hours), (Some(55.0), Some(8.0)));
    let nozzle = card.nozzle.expect("nozzle");
    assert_eq!((nozzle.min, nozzle.max), (Some(190.0), Some(230.0)));
    let silk = &page.filaments[1];
    assert!(silk.discontinued);
    assert_eq!((silk.nozzle, silk.drying), (None, None));
}

#[test]
fn every_word_searched_for_must_appear_in_the_brand_name_material_or_a_colour() {
    let catalogue = catalogue();
    let search = |q: &str| {
        ids(
            &catalogue,
            &Query {
                q: Some(q.to_string()),
                ..Query::default()
            },
        )
    };
    assert_eq!(search("bambu pla"), ["bambu-pla-basic", "bambu-pla-silk"]);
    assert_eq!(search("  JADE  "), ["bambu-pla-basic"]);
    assert_eq!(search("prusament orange"), ["prusa-petg"]);
    assert_eq!(search("silk+ gold"), ["bambu-pla-silk"]);
    assert!(search("prusament gold").is_empty());
    assert!(search("nobody").is_empty());
}

#[test]
fn filters_narrow_by_material_brand_colour_and_trait() {
    let catalogue = catalogue();
    let only = |query: Query| ids(&catalogue, &query);
    assert_eq!(
        only(Query {
            material: Some("petg".to_string()),
            ..Query::default()
        }),
        ["prusa-petg"]
    );
    assert_eq!(
        only(Query {
            brand: Some("brand-bambu".to_string()),
            ..Query::default()
        }),
        ["bambu-pla-basic", "bambu-pla-silk"]
    );
    // A multicolour filament belongs to the family of each of its colours.
    assert_eq!(
        only(Query {
            colour: Some(Family::Purple),
            ..Query::default()
        }),
        ["bambu-pla-silk"]
    );
    assert_eq!(
        only(Query {
            colour: Some(Family::White),
            ..Query::default()
        }),
        ["bambu-pla-basic"]
    );
    assert_eq!(
        only(Query {
            with_trait: Some("silk".to_string()),
            ..Query::default()
        }),
        ["bambu-pla-silk"]
    );
    // In any case, as the material is.
    assert_eq!(
        only(Query {
            with_trait: Some("Silk".to_string()),
            ..Query::default()
        }),
        ["bambu-pla-silk"]
    );
    // A trait set to false is not one the colour has.
    assert!(
        only(Query {
            with_trait: Some("matte".to_string()),
            ..Query::default()
        })
        .is_empty()
    );
    assert_eq!(
        only(Query {
            material: Some("PLA".to_string()),
            colour: Some(Family::Orange),
            ..Query::default()
        }),
        Vec::<String>::new()
    );
}

#[test]
fn a_page_skips_and_limits_but_reports_every_match() {
    let catalogue = catalogue();
    let page = catalogue.search(
        &Query {
            offset: Some(1),
            limit: Some(1),
            ..Query::default()
        },
        &Owned::new(),
    );
    assert_eq!(page.total, 3);
    assert_eq!(page.offset, 1);
    let ids: Vec<&str> = page.filaments.iter().map(|card| card.id).collect();
    assert_eq!(ids, ["bambu-pla-silk"]);
    let past_the_end = catalogue.search(
        &Query {
            offset: Some(10),
            ..Query::default()
        },
        &Owned::new(),
    );
    assert_eq!(past_the_end.total, 3);
    assert!(past_the_end.filaments.is_empty());
}

#[test]
fn a_card_counts_the_spools_you_own_and_only_what_i_own_keeps_those() {
    let catalogue = catalogue();
    let owned = Owned::from([
        (BASIC_RED.to_string(), 2),
        (BASIC_JADE.to_string(), 1),
        (PETG_ORANGE.to_string(), 0),
    ]);
    let page = catalogue.search(&Query::default(), &owned);
    let counts: Vec<(&str, usize)> = page
        .filaments
        .iter()
        .map(|card| (card.id, card.owned))
        .collect();
    assert_eq!(
        counts,
        [
            ("bambu-pla-basic", 3),
            ("bambu-pla-silk", 0),
            ("prusa-petg", 0)
        ]
    );
    let mine = catalogue.search(
        &Query {
            owned: true,
            ..Query::default()
        },
        &owned,
    );
    assert_eq!(mine.total, 1);
    assert_eq!(mine.filaments[0].id, "bambu-pla-basic");
}

#[test]
fn a_colour_is_found_with_its_filament() {
    let catalogue = catalogue();
    let (filament, colour) = catalogue.colour(BASIC_JADE).expect("colour");
    assert_eq!(
        (filament.id.as_str(), colour.name.as_str()),
        ("bambu-pla-basic", "Jade White")
    );
    assert!(
        catalogue
            .colour("0f6c2f6e-0001-4000-8000-0000000000ff")
            .is_none()
    );
}

#[test]
fn a_filament_shows_its_colours_settings_and_where_to_buy_each_size() {
    let catalogue = catalogue();
    let basic = catalogue.filament("bambu-pla-basic").expect("filament");
    assert_eq!(basic.density, Some(1.26));
    assert_eq!(
        basic.data_sheet_url.as_deref(),
        Some("https://example.test/pla-basic.pdf")
    );
    let red = &basic.colours[0];
    assert_eq!(
        (red.name.as_str(), red.hex.as_deref()),
        ("Red", Some("#C12E1F"))
    );
    assert_eq!(red.transmission_distance, Some(1.6));
    assert!(red.traits.is_empty() && red.hexes.is_empty());

    // Across the colours: one entry per weight, diameter and refill, naming each store once.
    let sizes: Vec<(f64, f64, bool, Option<f64>)> = basic
        .sizes
        .iter()
        .map(|size| {
            (
                size.weight,
                size.diameter,
                size.refill,
                size.empty_spool_weight,
            )
        })
        .collect();
    assert_eq!(
        sizes,
        [
            (1000.0, 1.75, false, Some(250.0)),
            (1000.0, 1.75, true, None),
            (1000.0, 2.85, false, None),
        ]
    );
    assert_eq!(basic.sizes[0].stores, ["Bambu Lab Store", "Other Shop"]);
    assert!(basic.sizes[1].stores.is_empty());

    let silk = catalogue.filament("bambu-pla-silk").expect("filament");
    let dual = &silk.colours[1];
    assert_eq!(dual.hexes, ["#2850E0", "#8E3FC8"]);
    assert_eq!(dual.traits, ["coextruded", "silk"]);
    assert!(dual.discontinued);

    assert!(catalogue.filament("orphan").is_none());
    assert!(catalogue.filament("missing").is_none());
}

#[test]
fn each_colour_has_its_own_sizes_barcodes_and_store_links() {
    let catalogue = catalogue();
    let basic = catalogue.filament("bambu-pla-basic").expect("filament");
    let red = &basic.colours[0];
    // Each colour links to its own page at each store. A link to a store the snapshot does not
    // list is left out.
    let link = |store: &str, url: &str| StoreLink {
        store: store.to_string(),
        url: url.to_string(),
    };
    let jade = &basic.colours[1];
    // A refill is one whether the dataset marks it the older way or by its container.
    let jade_sizes: Vec<(f64, f64, bool)> = jade
        .sizes
        .iter()
        .map(|size| (size.weight, size.diameter, size.refill))
        .collect();
    assert_eq!(
        jade_sizes,
        [
            (1000.0, 1.75, false),
            (1000.0, 1.75, true),
            (1000.0, 2.85, false)
        ]
    );
    // The barcode is the GTIN, or the older EAN when there is no GTIN.
    assert_eq!(red.sizes[0].barcode.as_deref(), Some("6975337030128"));
    assert_eq!(jade.sizes[0].barcode.as_deref(), Some("6975337030135"));
    assert_eq!(jade.sizes[1].barcode, None);
    assert_eq!(
        jade.sizes[0].stores,
        [
            link("Bambu Lab Store", "https://example.test/bambu/jade"),
            link("Other Shop", "https://example.test/other/jade"),
        ]
    );
    assert_eq!(
        red.sizes[0].stores,
        [link("Bambu Lab Store", "https://example.test/bambu/red")]
    );
    assert_eq!(red.sizes[0].empty_spool_weight, Some(250.0));
    assert!(red.sizes[1].refill);
}

#[test]
fn a_snapshot_that_is_not_one_is_refused() {
    assert!(Catalogue::from_json(b"{}").is_err());
    assert!(Catalogue::from_json(b"not json").is_err());
    assert!(Catalogue::default().is_empty());
    assert!(!catalogue().is_empty());
}
