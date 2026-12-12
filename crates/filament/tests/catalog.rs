//! The catalog built from a small Open Filament Database snapshot.

use filament::catalog::Catalog;
use filament::catalog::Family;
use filament::catalog::Owned;
use filament::catalog::Query;
use filament::catalog::StoreLink;

/// Color ids in the fixture.
const BASIC_RED: &str = "0f6c2f6e-0001-4000-8000-000000000001";
const BASIC_JADE: &str = "0f6c2f6e-0001-4000-8000-000000000002";
const PETG_ORANGE: &str = "0f6c2f6e-0001-4000-8000-000000000005";

fn catalog() -> Catalog {
    Catalog::from_json(include_bytes!("fixtures/catalog/ofdb.json")).expect("snapshot")
}

fn ids(catalog: &Catalog, query: &Query) -> Vec<String> {
    let page = catalog.search(query, &Owned::new());
    page.filaments
        .iter()
        .map(|card| card.id.to_string())
        .collect()
}

#[test]
fn the_overview_counts_what_can_be_shown_and_carries_the_credit() {
    let catalog = catalog();
    let overview = catalog.overview();
    assert_eq!(overview.version, Some("2026.12.10"));
    assert!(
        overview
            .attribution
            .expect("credit")
            .starts_with("Catalog data from the Open Filament Database")
    );
    // The filament whose brand is missing cannot be shown, and a brand with no filaments is
    // not one the catalog offers.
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
    assert_eq!(overview.colors.first(), Some(&Family::Red));
}

#[test]
fn every_filament_is_listed_by_brand_then_name() {
    let catalog = catalog();
    let page = catalog.search(&Query::default(), &Owned::new());
    assert_eq!(page.total, 3);
    assert_eq!(
        ids(&catalog, &Query::default()),
        ["bambu-pla-basic", "bambu-pla-silk", "prusa-petg"]
    );
    let card = &page.filaments[0];
    assert_eq!(
        (card.brand, card.name, card.material),
        ("Bambu Lab", "PLA Basic", "PLA")
    );
    assert_eq!(card.diameters, [1.75, 2.85]);
    assert_eq!(card.color_count, 2);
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
fn every_word_searched_for_must_appear_in_the_brand_name_material_or_a_color() {
    let catalog = catalog();
    let search = |q: &str| {
        ids(
            &catalog,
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
fn filters_narrow_by_material_brand_color_and_trait() {
    let catalog = catalog();
    let only = |query: Query| ids(&catalog, &query);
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
    // A multicolor filament belongs to the family of each of its colors.
    assert_eq!(
        only(Query {
            color: Some(Family::Purple),
            ..Query::default()
        }),
        ["bambu-pla-silk"]
    );
    assert_eq!(
        only(Query {
            color: Some(Family::White),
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
    // A trait set to false is not one the color has.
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
            color: Some(Family::Orange),
            ..Query::default()
        }),
        Vec::<String>::new()
    );
}

#[test]
fn a_page_skips_and_limits_but_reports_every_match() {
    let catalog = catalog();
    let page = catalog.search(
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
    let past_the_end = catalog.search(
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
    let catalog = catalog();
    let owned = Owned::from([
        (BASIC_RED.to_string(), 2),
        (BASIC_JADE.to_string(), 1),
        (PETG_ORANGE.to_string(), 0),
    ]);
    let page = catalog.search(&Query::default(), &owned);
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
    let mine = catalog.search(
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
fn a_color_is_found_with_its_filament() {
    let catalog = catalog();
    let (filament, color) = catalog.color(BASIC_JADE).expect("color");
    assert_eq!(
        (filament.id.as_str(), color.name.as_str()),
        ("bambu-pla-basic", "Jade White")
    );
    assert!(
        catalog
            .color("0f6c2f6e-0001-4000-8000-0000000000ff")
            .is_none()
    );
}

#[test]
fn a_filament_shows_its_colors_settings_and_where_to_buy_each_size() {
    let catalog = catalog();
    let basic = catalog.filament("bambu-pla-basic").expect("filament");
    assert_eq!(basic.density, Some(1.26));
    assert_eq!(
        basic.data_sheet_url.as_deref(),
        Some("https://example.test/pla-basic.pdf")
    );
    let red = &basic.colors[0];
    assert_eq!(
        (red.name.as_str(), red.hex.as_deref()),
        ("Red", Some("#C12E1F"))
    );
    assert_eq!(red.transmission_distance, Some(1.6));
    assert!(red.traits.is_empty() && red.hexes.is_empty());

    // Across the colors: one entry per weight, diameter and refill, naming each store once.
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

    let silk = catalog.filament("bambu-pla-silk").expect("filament");
    let dual = &silk.colors[1];
    assert_eq!(dual.hexes, ["#2850E0", "#8E3FC8"]);
    assert_eq!(dual.traits, ["coextruded", "silk"]);
    assert!(dual.discontinued);

    assert!(catalog.filament("orphan").is_none());
    assert!(catalog.filament("missing").is_none());
}

#[test]
fn each_color_has_its_own_sizes_barcodes_and_store_links() {
    let catalog = catalog();
    let basic = catalog.filament("bambu-pla-basic").expect("filament");
    let red = &basic.colors[0];
    // Each color links to its own page at each store. A link to a store the snapshot does not
    // list is left out.
    let link = |store: &str, url: &str| StoreLink {
        store: store.to_string(),
        url: url.to_string(),
    };
    let jade = &basic.colors[1];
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
    assert!(Catalog::from_json(b"{}").is_err());
    assert!(Catalog::from_json(b"not json").is_err());
    assert!(Catalog::default().is_empty());
    assert!(!catalog().is_empty());
}

#[test]
fn a_printer_slot_finds_its_brand_product_and_nearest_color() {
    let catalog = catalog();
    let (filament, color) = catalog
        .slot_color("Bambu Lab", "PLA Basic", "#C42F22")
        .expect("found");
    assert_eq!(
        (filament.id.as_str(), color.id.as_str()),
        ("bambu-pla-basic", BASIC_RED)
    );
    let (_, white) = catalog
        .slot_color("bambulab", "basic pla", "FFFFFFFF")
        .expect("found");
    assert_eq!(white.id, BASIC_JADE);
    // Another brand's color of the same hex, a product the brand lacks, and a color too far off
    // all find nothing.
    assert!(
        catalog
            .slot_color("Bambu Lab", "PLA Basic", "#FF6A13")
            .is_none()
    );
    assert!(catalog.slot_color("Bambu Lab", "PETG", "#FF6A13").is_none());
    assert!(
        catalog
            .slot_color("Prusament", "PETG", "#FF6A13")
            .is_some_and(|(_, c)| c.id == PETG_ORANGE)
    );
}
