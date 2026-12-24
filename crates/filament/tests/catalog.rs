//! The catalog as Prism3D reads it: the test catalog, with the published schema, loaded into
//! memory and asked with SQL (ADR 0018).

use filament::catalog::Catalog;
use filament::catalog::CatalogLocale;
use filament::catalog::Entry;
use filament::catalog::ErratumKind;
use filament::catalog::Error;
use filament::catalog::Family;
use filament::catalog::Hardness;
use filament::catalog::MAX_QUERY;
use filament::catalog::MAX_WORDS;
use filament::catalog::Made;
use filament::catalog::Owned;
use filament::catalog::Query;
use filament::catalog::Source;
use filament::catalog::StoreLink;
use filament::catalog::TypeSource;
use filament::catalog::Unreadable;

/// Color ids in the test catalog.
const BASIC_RED: &str = "0f6c2f6e-0001-4000-8000-000000000001";
const BASIC_JADE: &str = "0f6c2f6e-0001-4000-8000-000000000002";
const PETG_ORANGE: &str = "0f6c2f6e-0001-4000-8000-000000000005";
/// OpenPrintTag's id for Red, kept in `color_aliases`.
const RED_ALIAS: &str = "7a1d0c2e-0002-4000-8000-000000000001";
const ELEGOO_PLA: &str = "2b918e7f-a640-583d-a88a-1f3c4d01dd2d";
const POLYMAKER_PLA: &str = "d21a7b92-1449-50cd-a5a5-6765c1c91bc9";

fn catalog() -> Catalog {
    Catalog::open(test_support::catalog())
        .expect("readable")
        .expect("a catalog")
}

fn ids(catalog: &Catalog, query: &Query) -> Vec<String> {
    let page = catalog.search(query, &Owned::new()).expect("query");
    page.filaments.into_iter().map(|card| card.id).collect()
}

/// A catalog folder of its own, written from `schema` and `rows`.
fn written(name: &str, schema: &str, rows: &str) -> std::path::PathBuf {
    let folder =
        std::env::temp_dir().join(format!("prism3d-catalog-{name}-{}", std::process::id()));
    test_support::write_catalog(&folder, schema, rows);
    folder
}

#[test]
fn sourced_single_and_multicolor_codes_take_precedence_over_reviewed_fallbacks() {
    let blue_purple = "0f6c2f6e-0001-4000-8000-000000000004";
    let rows = format!(
        "{}\n
        UPDATE colors SET hex = NULL WHERE id = '{blue_purple}';
        INSERT INTO color_swatches VALUES ('{BASIC_RED}', '#994433'), ('{blue_purple}', '#EECC22');",
        test_support::CATALOG_ROWS,
    );
    let folder = written("sourced-swatches", test_support::CATALOG_SCHEMA, &rows);
    let catalog = Catalog::open(&folder).expect("readable").expect("catalog");
    for filament in ["bambu-pla-basic", "bambu-pla-silk"] {
        assert_eq!(
            catalog.approximate_swatches(filament).expect("catalog"),
            Default::default()
        );
    }
    let page = catalog
        .search(
            &Query {
                brand: Some("brand-bambu".into()),
                ..Query::default()
            },
            &Owned::new(),
        )
        .expect("catalog");
    assert_eq!(page.filaments[0].swatches[3].as_deref(), Some("#C12E1F"));
    assert_eq!(page.filaments[1].swatches[0].as_deref(), Some("#2850E0"));
}

#[test]
fn an_invalid_display_swatch_is_refused_when_the_catalog_opens() {
    let rows = format!(
        "{}\nINSERT INTO color_swatches VALUES ('{BASIC_RED}', '#FF8CZZ');",
        test_support::CATALOG_ROWS,
    );
    let folder = written("invalid-swatch", test_support::CATALOG_SCHEMA, &rows);
    let Err(Unreadable::Rows { place, found, .. }) = Catalog::open(&folder) else {
        panic!("the invalid display swatch should be rejected");
    };
    assert_eq!(place, "color_swatches.hex");
    assert_eq!(found, [BASIC_RED]);
}

#[test]
fn an_unreadable_swatch_id_is_not_silently_treated_as_no_approximation() {
    use rusqlite::types::Type;

    let rows = format!(
        "{}\n
        INSERT INTO colors (id, filament_id, name, origin) VALUES (x'81', 'bambu-pla-basic', 'Clay', 'ofdb');
        INSERT INTO color_swatches VALUES (x'81', '#884422');",
        test_support::CATALOG_ROWS,
    );
    let folder = written("invalid-swatch-id", test_support::CATALOG_SCHEMA, &rows);
    let catalog = Catalog::open(&folder).expect("readable").expect("catalog");
    let error = catalog
        .approximate_swatches("bambu-pla-basic")
        .expect_err("unreadable color ID");
    assert!(matches!(
        error,
        Error::Failed(rusqlite::Error::InvalidColumnType(0, _, Type::Blob))
    ));
}

#[test]
fn display_name_prefers_the_requested_region_then_the_language() {
    let catalog = catalog();
    for (tag, name) in [
        ("PT-br", Some("Escarlate")),
        ("pt-PT", Some("Vermelho")),
        ("pt-BR-u-nu-latn", Some("Escarlate")),
        ("fr", None),
        ("ptx", None),
    ] {
        let locale = CatalogLocale::parse(Some(tag)).expect("language");
        let actual = catalog.localized_name(BASIC_RED, &locale).expect("answer");
        assert_eq!(actual.as_deref(), name, "{tag}");
    }
}

#[test]
fn a_locale_without_a_reviewed_color_name_leaves_it_out_of_the_grid_names() {
    let catalog = catalog();
    let locale = CatalogLocale::parse(Some("pt")).expect("language");
    let names = catalog
        .localized_names("bambu-pla-basic", &locale)
        .expect("names");
    assert_eq!(
        names,
        [(BASIC_RED.to_owned(), "Vermelho".to_owned())].into()
    );
    assert_eq!(
        catalog.localized_name(BASIC_JADE, &locale).expect("answer"),
        None
    );
}

#[test]
fn an_unreadable_display_name_is_a_query_error_not_a_missing_translation() {
    use rusqlite::types::Type;

    // SQLite's TEXT affinity still permits a blob. An unreadable value is not an omitted row.
    let rows = format!(
        "{}\nUPDATE color_names SET name = x'81' WHERE color_id = '{BASIC_RED}' AND locale = 'pt';",
        test_support::CATALOG_ROWS,
    );
    let folder = written("localized-name-type", test_support::CATALOG_SCHEMA, &rows);
    let catalog = Catalog::open(&folder)
        .expect("readable schema")
        .expect("catalog");
    let locale = CatalogLocale::parse(Some("pt")).expect("language");

    let grid = catalog
        .localized_names("bambu-pla-basic", &locale)
        .expect_err("malformed name must not disappear from the grid");
    assert!(
        matches!(
            grid,
            Error::Failed(rusqlite::Error::InvalidColumnType(1, _, Type::Blob))
        ),
        "{grid:?}"
    );
    let detail = catalog
        .localized_name(BASIC_RED, &locale)
        .expect_err("malformed name must not become a fallback");
    assert!(
        matches!(
            detail,
            Error::Failed(rusqlite::Error::InvalidColumnType(0, _, Type::Blob))
        ),
        "{detail:?}"
    );
}

#[test]
fn a_display_name_does_not_change_the_canonical_color_on_a_label() {
    let catalog = catalog();
    let (filament, color) = catalog.color(RED_ALIAS).expect("lookup").expect("color");
    let label = filament::label::Label::for_color(
        &filament,
        &color,
        filament::label::Choices::COLOR,
        "https://example.test".to_owned(),
    );
    assert_eq!(label.color, "Red");
    assert_eq!(color.id, BASIC_RED);
}

#[test]
fn search_only_adds_the_one_display_name_for_that_locale() {
    let catalog = catalog();
    for (tag, term, total) in [
        (Some("pt-PT"), "Bambu vermelho", 1),
        (Some("pt-BR"), "Bambu escarlate", 1),
        (Some("pt-BR"), "vermelho", 0),
        (Some("pt-BR"), "red", 1),
        (Some("fr"), "escarlate", 0),
        (None, "escarlate", 0),
    ] {
        let locale = CatalogLocale::parse(tag);
        let query = Query {
            q: Some(term.into()),
            ..Query::default()
        };
        let page = catalog
            .search_for_locale(&query, &Owned::new(), locale.as_ref())
            .expect("answer");
        assert_eq!(page.total, total, "{tag:?}: {term}");
        assert_eq!(
            page.filaments
                .iter()
                .map(|card| card.id.as_str())
                .collect::<Vec<_>>(),
            if total == 1 {
                vec!["bambu-pla-basic"]
            } else {
                vec![]
            },
        );
    }
    let query = Query {
        q: Some("Escarlate".into()),
        ..Query::default()
    };
    assert_eq!(ids(&catalog, &query), Vec::<String>::new());
}

#[test]
fn the_overview_counts_what_can_be_shown_and_carries_the_credit() {
    let catalog = catalog();
    let overview = catalog.overview().expect("query");
    assert_eq!(overview.version, Some("2026.12.12.1"));
    let credit = overview.attribution.expect("credit");
    // The credit of each source the test catalog lists, the one it starts from first.
    assert_eq!(
        credit,
        "Catalog data from the Open Filament Database (SimplyPrint, MIT, \
         https://openfilamentdatabase.org), makers' own technical data sheets, each linked from \
         its filament (gathered by burdick-dev, MIT, \
         https://github.com/burdick-dev/prism3d-filament-catalog) and OpenPrintTag (Prusa \
         Research, MIT, https://openprinttag.org). Each value names the catalog it came from. \
         Wrong color or setting? Correct it at that catalog."
    );
    assert_eq!(overview.filament_count, 5);
    assert_eq!(overview.brand_count, 4);
    let materials: Vec<(&str, usize)> = overview
        .materials
        .iter()
        .map(|facet| (facet.name.as_str(), facet.count))
        .collect();
    assert_eq!(materials, [("PLA", 4), ("PETG", 1)]);
    let brands: Vec<(&str, usize)> = overview
        .brands
        .iter()
        .map(|facet| (facet.name.as_str(), facet.count))
        .collect();
    assert_eq!(
        brands,
        [
            ("Bambu Lab", 2),
            ("Elegoo", 1),
            ("Polymaker", 1),
            ("Prusament", 1)
        ]
    );
    assert_eq!(overview.brands[0].id, "brand-bambu");
    assert_eq!(overview.colors.first(), Some(&Family::Red));
}

#[test]
fn every_filament_is_listed_by_brand_then_name() {
    let catalog = catalog();
    let page = catalog
        .search(&Query::default(), &Owned::new())
        .expect("query");
    assert_eq!(page.total, 5);
    assert_eq!(
        ids(&catalog, &Query::default()),
        [
            "bambu-pla-basic",
            "bambu-pla-silk",
            ELEGOO_PLA,
            POLYMAKER_PLA,
            "prusa-petg"
        ]
    );
    let card = &page.filaments[0];
    assert_eq!(
        (
            card.brand.as_str(),
            card.name.as_str(),
            card.material.as_str()
        ),
        ("Bambu Lab", "PLA Basic", "PLA")
    );
    assert_eq!(card.diameters, [1.75, 2.85]);
    assert_eq!(card.color_count, 4);
    // Its colors by name.
    assert_eq!(
        card.swatches
            .iter()
            .map(Option::as_deref)
            .collect::<Vec<_>>(),
        ["#0086D6", "#FFFFFF", "#A5DAC2", "#C12E1F"].map(Some)
    );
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
    assert_eq!(search("polyterra"), [POLYMAKER_PLA]);
    assert!(search("prusament gold").is_empty());
    assert!(search("nobody").is_empty());
    // A word is matched as text, never as a pattern.
    assert!(search("%").is_empty());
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
    // A multicolor filament belongs to the family of each of its colors, as the catalog names them.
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
    for with_trait in ["silk", "Silk"] {
        assert_eq!(
            only(Query {
                with_trait: Some(with_trait.to_string()),
                ..Query::default()
            }),
            ["bambu-pla-silk"]
        );
    }
    assert_eq!(
        only(Query {
            with_trait: Some("matte".to_string()),
            ..Query::default()
        }),
        ["bambu-pla-basic"]
    );
    assert!(
        only(Query {
            material: Some("PLA".to_string()),
            color: Some(Family::Orange),
            ..Query::default()
        })
        .is_empty()
    );
}

#[test]
fn a_page_skips_and_limits_but_reports_every_match() {
    let catalog = catalog();
    let page = catalog
        .search(
            &Query {
                offset: Some(1),
                limit: Some(1),
                ..Query::default()
            },
            &Owned::new(),
        )
        .expect("query");
    assert_eq!(page.total, 5);
    assert_eq!(page.offset, 1);
    let ids: Vec<&str> = page.filaments.iter().map(|card| card.id.as_str()).collect();
    assert_eq!(ids, ["bambu-pla-silk"]);
    let past_the_end = catalog
        .search(
            &Query {
                offset: Some(10),
                ..Query::default()
            },
            &Owned::new(),
        )
        .expect("query");
    assert_eq!(past_the_end.total, 5);
    assert!(past_the_end.filaments.is_empty());
}

#[test]
fn a_card_counts_the_spools_you_own_and_only_what_i_own_keeps_those() {
    let catalog = catalog();
    // A spool saved with another source's id for a color counts for that color.
    let owned = Owned::from([
        (BASIC_RED.to_string(), 2),
        (RED_ALIAS.to_string(), 1),
        (BASIC_JADE.to_string(), 1),
        (PETG_ORANGE.to_string(), 0),
        ("0f6c2f6e-0001-4000-8000-0000000000ff".to_string(), 5),
    ]);
    let page = catalog.search(&Query::default(), &owned).expect("query");
    let counts: Vec<(&str, usize)> = page
        .filaments
        .iter()
        .map(|card| (card.id.as_str(), card.owned))
        .collect();
    assert_eq!(
        counts,
        [
            ("bambu-pla-basic", 4),
            ("bambu-pla-silk", 0),
            (ELEGOO_PLA, 0),
            (POLYMAKER_PLA, 0),
            ("prusa-petg", 0)
        ]
    );
    let mine = catalog
        .search(
            &Query {
                owned: true,
                ..Query::default()
            },
            &owned,
        )
        .expect("query");
    assert_eq!(mine.total, 1);
    assert_eq!(mine.filaments[0].id, "bambu-pla-basic");
}

#[test]
fn a_color_is_found_by_its_id_or_another_sources_id_for_it() {
    let catalog = catalog();
    let (filament, color) = catalog.color(BASIC_JADE).expect("query").expect("color");
    assert_eq!(
        (filament.id.as_str(), color.name.as_str()),
        ("bambu-pla-basic", "Jade White")
    );
    // The filament lists every color, the one found among them.
    assert_eq!(filament.colors.len(), 4);
    let (_, red) = catalog.color(RED_ALIAS).expect("query").expect("by alias");
    assert_eq!(red.id, BASIC_RED);
}

#[test]
fn a_color_the_catalog_lacks_is_not_found_and_nothing_breaks() {
    // A spool added from a newer catalog keeps its id; this catalog answers that it lacks it.
    let catalog = catalog();
    assert!(
        catalog
            .color("0f6c2f6e-0001-4000-8000-0000000000ff")
            .expect("query")
            .is_none()
    );
    assert!(catalog.color("").expect("query").is_none());
    assert!(catalog.filament("missing").expect("query").is_none());
}

#[test]
fn a_filament_shows_its_settings_and_colors_with_where_each_value_came_from() {
    let catalog = catalog();
    let basic = catalog
        .filament("bambu-pla-basic")
        .expect("query")
        .expect("filament");
    assert_eq!(basic.origin, Source::OpenFilamentDatabase);
    assert_eq!(basic.brand.name, "Bambu Lab");
    assert_eq!(basic.density, Some(1.26));
    assert_eq!(
        basic.sources.get("density"),
        Some(Source::OpenFilamentDatabase)
    );
    let chamber = basic.chamber.expect("chamber");
    assert_eq!((chamber.min, chamber.max), (Some(15.0), Some(35.0)));
    assert_eq!(basic.sources.get("chamber"), Some(Source::OpenPrintTag));
    let hardness = basic.shore_hardness.expect("hardness");
    assert_eq!((hardness.scale, hardness.value), ('D', 83.0));
    assert_eq!(basic.fan, None);
    assert_eq!(
        basic.data_sheet_url.as_deref(),
        Some("https://example.test/pla-basic.pdf")
    );
    let names: Vec<&str> = basic
        .colors
        .iter()
        .map(|color| color.name.as_str())
        .collect();
    assert_eq!(names, ["Cyan", "Jade White", "Mint", "Red"]);
    let red = &basic.colors[3];
    assert_eq!(red.hex.as_deref(), Some("#C12E1F"));
    assert_eq!(red.transmission_distance, Some(1.6));
    assert_eq!(red.lab, Some([45.1, 58.2, 41.7]));
    assert_eq!(red.traits, ["matte"]);
    assert_eq!(red.pantone.as_deref(), Some("7626 C"));
    assert_eq!(red.sources.get("pantone"), Some(Source::OpenPrintTag));
    // FilamentColors.xyz was retired, its rows removed: Prism3D knows it no more.
    assert_eq!(Source::from_id("filamentcolors"), None);
    assert_eq!(basic.colors[0].origin, Source::OpenPrintTag);
}

#[test]
fn shore_hardness_keeps_the_scale_and_prefers_a_when_both_are_given() {
    let soft = Hardness {
        scale: 'A',
        value: 95.0,
    };
    let hard = Hardness {
        scale: 'D',
        value: 83.0,
    };
    assert_eq!(Hardness::of(None, None), None);
    assert_eq!(Hardness::of(Some(95.0), None), Some(soft));
    assert_eq!(Hardness::of(None, Some(83.0)), Some(hard));
    assert_eq!(Hardness::of(Some(95.0), Some(83.0)), Some(soft));
}

#[test]
fn a_filaments_field_credits_include_only_the_sources_that_supplied_values() {
    let rows = rows_with("'{\"density\":\"ofdb\"}'", "NULL");
    let folder = written("field-credits", test_support::CATALOG_SCHEMA, &rows);
    let catalog = Catalog::open(&folder).expect("readable").expect("catalog");
    let basic = catalog.filament("bambu-pla-basic").unwrap().unwrap();
    let credit = catalog
        .credit(&basic.sources.used().collect())
        .expect("query")
        .expect("credit");
    assert_eq!(
        credit,
        "Catalog data from the Open Filament Database (SimplyPrint, MIT, \
         https://openfilamentdatabase.org) and OpenPrintTag (Prusa Research, MIT, \
         https://openprinttag.org). Each value names the catalog it came from. Wrong color or \
         setting? Correct it at that catalog."
    );

    // A missing sources map does not imply the origin supplied each value.
    let silk = catalog.filament("bambu-pla-silk").unwrap().unwrap();
    assert_eq!(silk.origin, Source::OpenFilamentDatabase);
    assert_eq!(silk.density, Some(1.32));
    assert_eq!(
        catalog.credit(&silk.sources.used().collect()).unwrap(),
        None
    );
}

#[test]
fn a_filament_carries_its_type_with_each_default_and_usual_range_and_where_it_came_from() {
    let catalog = catalog();
    let basic = catalog
        .filament("bambu-pla-basic")
        .expect("query")
        .expect("filament");
    let pla = basic.filament_type.expect("a type");
    assert_eq!((pla.id.as_str(), pla.name.as_str()), ("pla", "PLA"));
    assert_eq!((pla.base.as_str(), pla.trait_name), ("PLA", None));
    let properties: Vec<&str> = pla.values.keys().map(String::as_str).collect();
    assert_eq!(
        properties,
        ["chamber", "density", "enclosure", "nozzle", "print_speed"]
    );

    // From the table, with the page that states it.
    let nozzle = &pla.values["nozzle"];
    let default = nozzle.default.expect("a default");
    assert_eq!((default.min, default.max), (Some(190.0), Some(220.0)));
    let usual = nozzle.usual.expect("a usual range");
    assert_eq!((usual.min, usual.max), (Some(190.0), Some(230.0)));
    assert_eq!(nozzle.source, TypeSource::Table);
    assert_eq!(
        nozzle.url.as_deref(),
        Some("https://example.test/guide/pla")
    );
    assert_eq!(nozzle.count, None);
    assert_eq!(nozzle.from_type.name, "PLA");

    // Worked out from the catalog's filaments: one value given as both ends, and how many state it.
    let density = &pla.values["density"];
    let default = density.default.expect("a default");
    assert_eq!((default.min, default.max), (Some(1.24), Some(1.24)));
    assert_eq!(density.source, TypeSource::Catalog);
    assert_eq!(density.count, Some(518));

    // The table says PLA needs no heated chamber: a value with no default and no range.
    let chamber = &pla.values["chamber"];
    assert_eq!((chamber.default, chamber.usual), (None, None));
    assert_eq!(chamber.source, TypeSource::Table);
    assert_eq!(chamber.level, None);

    // Whether it needs an enclosure is a level, not a number.
    let enclosure = &pla.values["enclosure"];
    assert_eq!(enclosure.level.as_deref(), Some("not_needed"));
    assert_eq!((enclosure.default, enclosure.usual), (None, None));
}

#[test]
fn a_trait_type_takes_its_bases_value_where_it_has_none_of_its_own() {
    let catalog = catalog();
    let silk = catalog
        .filament("bambu-pla-silk")
        .expect("query")
        .expect("filament");
    let silk = silk.filament_type.expect("a type");
    assert_eq!(silk.name, "Silk PLA");
    assert_eq!(
        (silk.base.as_str(), silk.trait_name.as_deref()),
        ("PLA", Some("Silk"))
    );
    let nozzle = &silk.values["nozzle"];
    assert_eq!(
        (nozzle.from_type.id.as_str(), nozzle.from_type.name.as_str()),
        ("silk-pla", "Silk PLA")
    );
    let drying = &silk.values["drying_temp"];
    assert_eq!(
        (drying.from_type.id.as_str(), drying.from_type.name.as_str()),
        ("pla", "PLA")
    );
    assert_eq!(drying.default.and_then(|range| range.min), Some(45.0));
}

#[test]
fn a_filament_the_catalog_gives_no_type_has_none() {
    let catalog = catalog();
    let polymaker = catalog
        .filament(POLYMAKER_PLA)
        .expect("query")
        .expect("filament");
    assert_eq!(polymaker.filament_type, None);
    let (petg, _) = catalog.color(PETG_ORANGE).expect("query").expect("color");
    let petg = petg.filament_type.expect("a type");
    assert_eq!(petg.id, "petg");
    let melting = &petg.values["melting_temperature"];
    assert_eq!((melting.default, melting.usual), (None, None));
    let enclosure = &petg.values["enclosure"];
    assert_eq!(
        (
            enclosure.level.as_deref(),
            enclosure.source,
            enclosure.count
        ),
        (Some("recommended"), TypeSource::Catalog, Some(9))
    );
}

#[test]
fn a_filament_sums_up_how_each_size_is_sold_across_its_colors() {
    let catalog = catalog();
    let basic = catalog
        .filament("bambu-pla-basic")
        .expect("query")
        .expect("filament");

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
    assert_eq!(
        basic.sizes[0].sources.get("empty_spool_weight"),
        Some(Source::OpenFilamentDatabase)
    );
    assert!(basic.sizes[1].stores.is_empty());

    let silk = catalog
        .filament("bambu-pla-silk")
        .expect("query")
        .expect("filament");
    let dual = &silk.colors[0];
    assert_eq!(dual.hexes, ["#2850E0", "#8E3FC8"]);
    assert_eq!(dual.traits, ["coextruded", "silk"]);
    assert!(dual.discontinued);
    assert!(silk.discontinued);
}

#[test]
fn each_result_from_a_data_sheet_names_its_source_in_order() {
    let catalog = catalog();
    let petg = catalog
        .filament("prusa-petg")
        .expect("query")
        .expect("filament");
    let results: Vec<(&str, Option<&str>, Option<f64>, Source)> = petg
        .datasheet
        .iter()
        .map(|result| {
            (
                result.property.as_str(),
                result.direction.as_deref(),
                result.amount.value,
                result.source,
            )
        })
        .collect();
    assert_eq!(
        results,
        [
            (
                "tensile_strength",
                Some("XY"),
                Some(50.0),
                Source::MakerDataSheet
            ),
            (
                "heat_deflection_045",
                None,
                Some(74.0),
                Source::MakerDataSheet
            ),
            (
                "vicat_softening",
                None,
                Some(85.0),
                Source::OpenFilamentDatabase
            ),
            (
                "melt_flow_rate",
                None,
                Some(20.0),
                Source::OpenFilamentDatabase
            ),
            ("tensile_modulus", Some("XY"), None, Source::MakerDataSheet),
            (
                "flexural_strength",
                None,
                Some(68.0),
                Source::MakerDataSheet
            ),
        ]
    );
    assert_eq!(petg.datasheet[0].amount.plus_minus, Some(1.5));
    assert_eq!(petg.datasheet[0].standard.as_deref(), Some("ISO 527"));
    assert_eq!(petg.sources.get("nozzle"), Some(Source::MakerDataSheet));
    assert_eq!(petg.min_nozzle, Some(0.25));
}

#[test]
fn a_result_carries_its_range_whether_it_is_approximate_and_how_its_pieces_were_made() {
    let catalog = catalog();
    let petg = catalog
        .filament("prusa-petg")
        .expect("query")
        .expect("filament");
    let range = &petg.datasheet[4];
    assert_eq!(
        (range.amount.value, range.amount.low, range.amount.high),
        (None, Some(1900.0), Some(2100.0))
    );
    assert!(!range.amount.approximate);
    assert_eq!(range.amount.made, Some(Made::Printed));
    let moulded = &petg.datasheet[5];
    assert_eq!((moulded.amount.low, moulded.amount.high), (None, None));
    assert!(moulded.amount.approximate);
    assert_eq!(moulded.amount.made, Some(Made::Moulded));
    assert_eq!(petg.datasheet[2].amount.made, None);
}

#[test]
fn a_filament_carries_the_values_its_sheets_state_that_the_catalog_held_back() {
    let catalog = catalog();
    let petg = catalog
        .filament("prusa-petg")
        .expect("query")
        .expect("filament");
    type Held<'a> = (Option<&'a str>, Option<&'a str>, Option<f64>, ErratumKind);
    let errata: Vec<Held> = petg
        .errata
        .iter()
        .map(|erratum| {
            (
                erratum.property.as_deref(),
                erratum.direction.as_deref(),
                erratum.value,
                erratum.kind,
            )
        })
        .collect();
    assert_eq!(
        errata,
        [
            (Some("bed"), None, Some(160.0), ErratumKind::FailedCheck),
            (
                Some("tensile_modulus"),
                Some("Z"),
                Some(1230.0),
                ErratumKind::Doubted
            ),
            (
                Some("elongation_at_break"),
                None,
                None,
                ErratumKind::ExcludedByRule
            ),
            (None, None, None, ErratumKind::NotFetched),
        ]
    );
    let doubted = &petg.errata[1];
    assert_eq!(doubted.source, Source::MakerDataSheet);
    assert_eq!(doubted.plus_minus, Some(1430.0));
    assert_eq!(doubted.unit.as_deref(), Some("MPa"));
    assert_eq!(
        doubted.quote.as_deref(),
        Some("Tensile modulus (Z) ISO 527 1230 ± 1430 MPa")
    );
    assert_eq!(
        doubted.url,
        "https://example.test/maker/prusament-petg-tds.pdf"
    );
    assert_eq!(
        doubted.reason,
        "it depends on its test piece, and its reader doubts the sheet's word that they were \
         printed: at 205 °C, outside the 230–250 °C it recommends"
    );

    let none = catalog
        .filament("bambu-pla-basic")
        .expect("query")
        .expect("filament");
    assert!(none.errata.is_empty());
    assert_eq!(ErratumKind::of("doubted"), Some(ErratumKind::Doubted));
    assert_eq!(
        ErratumKind::of("sheet_held_back"),
        Some(ErratumKind::SheetHeldBack)
    );
    assert_eq!(
        ErratumKind::of("not_fetched"),
        Some(ErratumKind::NotFetched)
    );
    assert_eq!(ErratumKind::of("not_read"), Some(ErratumKind::NotRead));
    assert_eq!(ErratumKind::of("misread"), None);
}

#[test]
fn each_color_has_its_own_sizes_barcodes_and_store_links() {
    let catalog = catalog();
    let basic = catalog
        .filament("bambu-pla-basic")
        .expect("query")
        .expect("filament");
    let link = |store: &str, url: &str| StoreLink {
        store: store.to_string(),
        url: url.to_string(),
    };
    let (jade, red) = (&basic.colors[1], &basic.colors[3]);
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
    assert_eq!(red.sizes[0].barcode.as_deref(), Some("6975337030128"));
    assert_eq!(red.sizes[0].sku.as_deref(), Some("10200"));
    assert_eq!(red.sizes[0].sources.get("sku"), Some(Source::OpenPrintTag));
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
fn a_printer_slot_finds_its_brand_product_and_nearest_color() {
    let catalog = catalog();
    let Entry { filament, color } = catalog
        .slot_color("Bambu Lab", "PLA Basic", "#C42F22")
        .expect("query")
        .expect("found");
    assert_eq!(
        (filament.id.as_str(), color.id.as_str()),
        ("bambu-pla-basic", BASIC_RED)
    );
    let white = catalog
        .slot_color("bambulab", "basic pla", "FFFFFFFF")
        .expect("query")
        .expect("found");
    assert_eq!(white.color.id, BASIC_JADE);
    // Another brand's color of the same hex, a product the brand lacks, and a color too far off
    // all find nothing.
    assert!(
        catalog
            .slot_color("Bambu Lab", "PLA Basic", "#FF6A13")
            .expect("query")
            .is_none()
    );
    assert!(
        catalog
            .slot_color("Bambu Lab", "PETG", "#FF6A13")
            .expect("query")
            .is_none()
    );
    assert!(
        catalog
            .slot_color("Prusament", "PETG", "#FF6A13")
            .expect("query")
            .is_some_and(|entry| entry.color.id == PETG_ORANGE)
    );
}

#[test]
fn without_a_catalog_there_is_none_and_an_empty_one_answers_nothing() {
    let nowhere = std::env::temp_dir().join("prism3d-no-catalog-here");
    assert!(Catalog::open(&nowhere).expect("no error").is_none());
    let empty = Catalog::empty();
    let overview = empty.overview().expect("query");
    assert_eq!((overview.filament_count, overview.brand_count), (0, 0));
    assert_eq!(overview.attribution, None);
    assert_eq!(overview.version, None);
    assert_eq!(
        empty
            .search(&Query::default(), &Owned::new())
            .expect("query")
            .total,
        0
    );
    assert!(empty.color(BASIC_RED).expect("query").is_none());
}

#[test]
fn a_catalog_whose_schema_is_not_the_published_one_is_refused() {
    let added = test_support::CATALOG_SCHEMA.replace(
        "CREATE TABLE brands(id text primary key, name text not null,",
        "CREATE TABLE brands(id text primary key, name text not null, country text,",
    );
    assert_ne!(added, test_support::CATALOG_SCHEMA);
    let rows = test_support::CATALOG_ROWS.replace(
        "insert into brands values (",
        "insert into brands (id, name, origin, missing_since) values (",
    );
    let folder = written("schema", &added, &rows);
    let refused = Catalog::open(&folder).expect_err("refused");
    assert!(
        matches!(&refused, Unreadable::Schema(differ) if differ == &["brands"]),
        "{refused}"
    );

    let no_index = test_support::CATALOG_SCHEMA
        .replace("CREATE INDEX colors_filament on colors(filament_id);", "");
    let folder = written("index", &no_index, test_support::CATALOG_ROWS);
    let refused = Catalog::open(&folder).expect_err("refused");
    assert!(
        matches!(&refused, Unreadable::Schema(differ) if differ == &["colors_filament"]),
        "{refused}"
    );
}

#[test]
fn a_catalog_naming_a_source_prism3d_does_not_know_is_refused() {
    let rows = format!(
        "{}\ninsert into sources values ('somewhere', 'Somewhere', 'MIT', \
         'https://example.test', 'Somewhere');",
        test_support::CATALOG_ROWS
    );
    let folder = written("source", test_support::CATALOG_SCHEMA, &rows);
    let refused = Catalog::open(&folder).expect_err("refused");
    assert!(
        matches!(&refused, Unreadable::UnknownSources(unknown) if unknown == &["somewhere"]),
        "{refused}"
    );
}

#[test]
fn a_file_that_is_not_a_catalog_is_refused() {
    let folder = std::env::temp_dir().join(format!("prism3d-catalog-junk-{}", std::process::id()));
    test_support::pack_catalog(&folder, b"not a database");
    assert!(Catalog::open(&folder).is_err());
    // An empty file is an empty database: it has none of the catalog's tables.
    test_support::pack_catalog(&folder, b"");
    assert!(Catalog::open(&folder).is_err());
}

#[test]
fn a_catalog_is_opened_only_with_the_manifest_that_names_its_sha256() {
    let folder = written(
        "manifest",
        test_support::CATALOG_SCHEMA,
        test_support::CATALOG_ROWS,
    );
    let manifest = folder.join("manifest.json");
    let named = std::fs::read_to_string(&manifest).expect("manifest");
    // A catalog.sqlite.gz from one version beside the manifest of another.
    let other = named.replace(r#""catalog.sqlite.gz": ""#, r#""catalog.sqlite.gz": "00"#);
    std::fs::write(&manifest, other).expect("manifest");
    let refused = Catalog::open(&folder).expect_err("refused");
    assert!(
        matches!(&refused, Unreadable::NotListedFile { actual, listed } if *listed == format!("00{actual}")),
        "{refused}"
    );
    std::fs::write(&manifest, r#"{"version": "x", "files": {}}"#).expect("manifest");
    let refused = Catalog::open(&folder).expect_err("refused");
    assert!(matches!(refused, Unreadable::Unlisted), "{refused}");
    std::fs::remove_file(&manifest).expect("manifest");
    assert!(Catalog::open(&folder).is_err());
}

#[test]
fn a_folder_where_the_catalogs_file_should_be_is_refused_as_an_unread_file() {
    let folder =
        std::env::temp_dir().join(format!("prism3d-catalog-folder-{}", std::process::id()));
    std::fs::create_dir_all(folder.join("catalog.sqlite.gz")).expect("folder");
    let refused = Catalog::open(&folder).expect_err("refused");
    assert!(matches!(refused, Unreadable::File(_)), "{refused}");
}

#[test]
fn a_catalog_file_that_is_not_gzip_is_refused_as_a_file_that_does_not_unpack() {
    use sha2::Digest;

    let folder = std::env::temp_dir().join(format!("prism3d-catalog-plain-{}", std::process::id()));
    std::fs::create_dir_all(&folder).expect("folder");
    let plain = b"a catalog nobody packed";
    let sha256: String = sha2::Sha256::digest(plain)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    std::fs::write(folder.join("catalog.sqlite.gz"), plain).expect("catalog");
    let manifest = serde_json::json!({ "version": "x", "files": { "catalog.sqlite.gz": sha256 } });
    std::fs::write(folder.join("manifest.json"), manifest.to_string()).expect("manifest");
    let refused = Catalog::open(&folder).expect_err("refused");
    assert!(matches!(refused, Unreadable::File(_)), "{refused}");
}

/// The test catalog's rows with `from` replaced by `to`, which must be there.
fn rows_with(from: &str, to: &str) -> String {
    let rows = test_support::CATALOG_ROWS.replacen(from, to, 1);
    assert_ne!(rows, test_support::CATALOG_ROWS, "{from}");
    rows
}

/// The table, or table and column, whose rows refused the catalog.
fn place(refused: &Unreadable) -> &str {
    match refused {
        Unreadable::Rows { place, .. } => place,
        other => panic!("rows at fault, not {other:?}"),
    }
}

/// The rows or values that refused the catalog.
fn found(refused: &Unreadable) -> &[String] {
    match refused {
        Unreadable::Rows { found, .. } => found,
        other => panic!("rows at fault, not {other:?}"),
    }
}

#[test]
fn a_catalog_whose_json_columns_do_not_parse_is_refused() {
    let broken = [
        ("'[\"#2850E0\",\"#8E3FC8\"]'", "'not json'", "colors.hexes"),
        (
            "'[\"blue\",\"purple\"]'",
            "'[\"blue\",\"teal\"]'",
            "colors.families",
        ),
        (
            "'[\"coextruded\",\"silk\"]'",
            "'{\"silk\": true}'",
            "colors.traits",
        ),
        ("'[1.75,2.85]'", "'[\"1.75\"]'", "filaments.diameters"),
        (
            "'{\"density\":\"ofdb\"}'",
            "'[\"ofdb\"]'",
            "filaments.sources",
        ),
        (
            "'{\"barcode\":\"ofdb\"}'",
            "'{\"barcode\":\"somewhere\"}'",
            "sizes.sources",
        ),
    ];
    for (at, (from, to, column)) in broken.into_iter().enumerate() {
        let folder = written(
            &format!("json-{at}"),
            test_support::CATALOG_SCHEMA,
            &rows_with(from, to),
        );
        let refused = Catalog::open(&folder).expect_err(column);
        assert_eq!(place(&refused), column, "{refused}");
    }
}

#[test]
fn a_catalog_whose_rows_name_a_source_it_does_not_list_is_refused() {
    let broken = [
        (
            "'Sky Blue', '#7EC8E3', NULL, 'openprinttag'",
            "'Sky Blue', '#7EC8E3', NULL, NULL",
            "colors.origin",
        ),
        (
            "'ISO 306', 'ofdb'",
            "'ISO 306', 'someone'",
            "measurements.source",
        ),
        (
            "('prusa-petg', 2, 'maker'",
            "('prusa-petg', 2, 'someone'",
            "errata.source",
        ),
    ];
    for (at, (from, to, column)) in broken.into_iter().enumerate() {
        let folder = written(
            &format!("origin-{at}"),
            test_support::CATALOG_SCHEMA,
            &rows_with(from, to),
        );
        let refused = Catalog::open(&folder).expect_err(column);
        assert_eq!(place(&refused), column, "{refused}");
    }
}

#[test]
fn an_erratum_the_page_could_not_read_is_skipped_but_fails_the_build_check() {
    let broken = [
        (
            "petg-tds.pdf', 'bed', NULL, 160.0,",
            "petg-tds.pdf', 'bed', NULL, 'hot',",
            "errata.value",
        ),
        (
            "petg-tds.pdf', 'bed', NULL,",
            "petg-tds.pdf', X'07', NULL,",
            "errata.property",
        ),
    ];
    for (at, (from, to, column)) in broken.into_iter().enumerate() {
        let folder = written(
            &format!("errata-type-{at}"),
            test_support::CATALOG_SCHEMA,
            &rows_with(from, to),
        );
        // A running service opens it, and loses only that footnote.
        let catalog = Catalog::open(&folder).expect("opens").expect("catalog");
        let petg = catalog
            .filament("prusa-petg")
            .expect("query")
            .expect("filament");
        let kept: Vec<Option<&str>> = petg
            .errata
            .iter()
            .map(|erratum| erratum.property.as_deref())
            .collect();
        assert_eq!(
            kept,
            [Some("tensile_modulus"), Some("elongation_at_break"), None]
        );
        // The image build's check refuses it, naming the column and the erratum.
        let refused = catalog.check_errata().expect_err(column);
        assert_eq!(place(&refused), column, "{refused}");
        assert_eq!(found(&refused), ["prusa-petg 0"], "{column}: {refused}");
    }
    let sound = catalog();
    assert!(sound.check_errata().is_ok());
}

#[test]
fn a_catalog_with_an_erratum_of_a_kind_prism3d_does_not_know_is_refused() {
    let rows = rows_with("'doubted');", "'guessed');");
    let folder = written("errata-kind", test_support::CATALOG_SCHEMA, &rows);
    let refused = Catalog::open(&folder).expect_err("refused");
    assert_eq!(place(&refused), "errata.kind", "{refused}");
    assert_eq!(found(&refused), ["guessed"], "{refused}");
}

#[test]
fn a_catalog_whose_filament_types_cannot_be_read_is_refused() {
    let broken = [
        (
            "NULL, 1, '{\"density\":\"ofdb\"}', NULL, 'silk-pla', NULL);",
            "NULL, 1, '{\"density\":\"ofdb\"}', NULL, 'glitter-pla', NULL);",
            "filaments.type_id",
            "glitter-pla",
        ),
        (
            "('petg', 'bed', 70.0",
            "('pctg', 'bed', 70.0",
            "type_values.type_id",
            "pctg",
        ),
        (
            "60.0, 'pla', 'table', 'https://example.test/guide/drying'",
            "60.0, 'pla-plus', 'table', 'https://example.test/guide/drying'",
            "type_values.from_type",
            "pla-plus",
        ),
        (
            "('petg', 'density'",
            "('petg', 'tensile_strength'",
            "type_values.property",
            "tensile_strength",
        ),
        (
            "'petg', 'catalog', NULL, 40",
            "'petg', 'guess', NULL, 40",
            "type_values.source",
            "guess",
        ),
        (
            "9, 'recommended'",
            "9, 'advised'",
            "type_values.level",
            "advised",
        ),
    ];
    for (at, (from, to, column, named)) in broken.into_iter().enumerate() {
        let folder = written(
            &format!("types-{at}"),
            test_support::CATALOG_SCHEMA,
            &rows_with(from, to),
        );
        let refused = Catalog::open(&folder).expect_err(column);
        assert_eq!(place(&refused), column, "{refused}");
        assert_eq!(found(&refused), [named], "{column}: {refused}");
    }
}

#[test]
fn a_catalog_whose_alias_is_another_colors_own_id_is_refused() {
    // Jade White's own id given to Red as an alias: the id would name two colors.
    let rows = format!(
        "{}\ninsert into color_aliases values ('{BASIC_JADE}', '{BASIC_RED}', 'openprinttag', NULL);",
        test_support::CATALOG_ROWS
    );
    let folder = written("alias", test_support::CATALOG_SCHEMA, &rows);
    let refused = Catalog::open(&folder).expect_err("refused");
    assert_eq!(place(&refused), "color_aliases", "{refused}");
    assert_eq!(found(&refused), [BASIC_JADE], "{refused}");

    let rows = format!(
        "{}\ninsert into color_aliases values ('an-alias', 'no-such-color', 'openprinttag', NULL);",
        test_support::CATALOG_ROWS
    );
    let folder = written("dangling", test_support::CATALOG_SCHEMA, &rows);
    let refused = Catalog::open(&folder).expect_err("refused");
    assert_eq!(place(&refused), "color_aliases", "{refused}");
    assert_eq!(found(&refused), ["an-alias"], "{refused}");
}

#[test]
fn a_search_too_long_to_answer_cheaply_is_refused_not_cut_short() {
    let catalog = catalog();
    let search = |q: String| {
        catalog.search(
            &Query {
                q: Some(q),
                ..Query::default()
            },
            &Owned::new(),
        )
    };
    let most = ["pla"; MAX_WORDS].join(" ");
    assert_eq!(search(most.clone()).expect("answered").total, 4);
    // One word more, and still short enough that only the number of words can refuse it.
    let wordy = format!("{most} basic");
    assert!(wordy.chars().count() <= MAX_QUERY);
    let refused = search(wordy).expect_err("refused");
    assert!(matches!(refused, Error::Refused(_)), "{refused}");
    // One word, so only its length can refuse it.
    let refused = search("p".repeat(MAX_QUERY + 1)).expect_err("refused");
    assert!(matches!(refused, Error::Refused(_)), "{refused}");
}
