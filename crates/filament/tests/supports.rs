//! A support filament: the catalog names it by the material it supports and "-S", such as ABS-S
//! for Bambu Lab's Support for ABS, and says what the maker's sheet says it is made of, HIPS.

use filament::catalog::Catalog;
use filament::catalog::Owned;
use filament::catalog::Query;

/// The test catalog with Bambu Lab Support for ABS, made of HIPS, and Raise3D's PA12-S, which
/// names no support in its name and has no sheet that says what it is made of.
fn catalog() -> Catalog {
    let rows = format!(
        "{}\n\
         insert into filaments values ('bambu-support-for-abs', 'brand-bambu', 'Support for ABS', \
         'ABS-S', 'ofdb', '[1.75]', NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, \
         NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, 0, '{{}}', NULL, NULL, \
         'HIPS');\n\
         insert into filaments values ('raise3d-pa12-s', 'brand-bambu', 'PA12-S', 'PA12-S', 'ofdb', \
         '[1.75]', NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, \
         NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, 0, '{{}}', NULL, NULL, NULL);\n",
        test_support::CATALOG_ROWS
    );
    let folder = std::env::temp_dir().join(format!(
        "prism3d-supports-catalog-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    test_support::write_catalog(&folder, test_support::CATALOG_SCHEMA, &rows);
    Catalog::open(&folder)
        .expect("readable")
        .expect("a catalog")
}

fn found(catalog: &Catalog, words: &str) -> Vec<String> {
    let query = Query {
        q: Some(words.into()),
        ..Query::default()
    };
    let page = catalog.search(&query, &Owned::new()).expect("query");
    page.filaments.into_iter().map(|card| card.id).collect()
}

#[test]
fn a_filament_says_what_it_is_made_of() {
    let catalog = catalog();
    let support = catalog
        .filament("bambu-support-for-abs")
        .expect("query")
        .expect("listed");
    assert_eq!(support.material, "ABS-S");
    assert_eq!(support.made_of.as_deref(), Some("HIPS"));
    let other = catalog
        .filament("raise3d-pa12-s")
        .expect("query")
        .expect("listed");
    assert_eq!(other.made_of, None);
}

#[test]
fn a_search_finds_a_support_by_what_it_is_made_of_and_by_the_word_support() {
    let catalog = catalog();
    assert_eq!(found(&catalog, "hips"), ["bambu-support-for-abs"]);
    assert_eq!(found(&catalog, "pa12 support"), ["raise3d-pa12-s"]);
    assert_eq!(
        found(&catalog, "abs support"),
        ["bambu-support-for-abs"],
        "ABS-S reads as ABS Support"
    );
}
