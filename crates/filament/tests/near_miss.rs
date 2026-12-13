//! Suggesting a link for a custom spool typed with a near miss (#123): a word one typo from the
//! catalog's, such as "Gary" for "Gray", counts as the catalog's when the hexes are close.

use filament::catalog::Catalog;
use filament::catalog::Named;

/// Elegoo PLA Sparkle in Dark Gray, `#555759`.
const DARK_GRAY: &str = "5d1c0000-0000-4000-8000-000000000001";
/// Bambu Lab PLA Basic in Mint, `#A5DAC2`.
const MINT: &str = "43928319-ff9d-56d8-8c09-826fa9f8f23e";
/// Bambu Lab PLA Basic in Minty, `#A5DAC4`: one letter from Mint.
const MINTY: &str = "5d1c0000-0000-4000-8000-000000000002";

/// The test catalog with Elegoo PLA Sparkle in Dark Gray and Bambu Lab PLA Basic in Minty added.
fn catalog() -> Catalog {
    let rows = format!(
        "{}\n\
         insert into filaments values ('elegoo-pla-sparkle', '35548d60-534c-589c-b1fc-77fbde19daf2', \
         'PLA Sparkle', 'PLA', 'ofdb', '[1.75]', NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, \
         NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, 0, '{{}}', NULL, \
         'pla');\n\
         insert into colors values ('{DARK_GRAY}', 'elegoo-pla-sparkle', 'Dark Gray', '#555759', \
         NULL, 'ofdb', '[]', '[\"gray\"]', NULL, NULL, NULL, NULL, NULL, NULL, '[]', NULL, NULL, \
         NULL, NULL, NULL, 0, '{{\"hex\":\"ofdb\"}}');\n\
         insert into colors values ('{MINTY}', 'bambu-pla-basic', 'Minty', '#A5DAC4', NULL, 'ofdb', \
         '[]', '[\"green\"]', NULL, NULL, NULL, NULL, NULL, NULL, '[]', NULL, NULL, NULL, NULL, \
         NULL, 0, '{{\"hex\":\"ofdb\"}}');\n",
        test_support::CATALOG_ROWS
    );
    let folder = std::env::temp_dir().join(format!(
        "prism3d-near-miss-catalog-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    test_support::write_catalog(&folder, test_support::CATALOG_SCHEMA, &rows);
    Catalog::open(&folder)
        .expect("readable")
        .expect("a catalog")
}

fn named<'a>(brand: &'a str, product: &'a str, color: &'a str, hex: Option<&'a str>) -> Named<'a> {
    Named {
        brand,
        material: "PLA",
        product,
        color,
        hex,
    }
}

#[test]
fn a_near_miss_with_a_close_hex_is_suggested() {
    let catalog = catalog();
    let found = |spool| catalog.matching_color(spool).expect("query");
    let gray = Some(DARK_GRAY.to_string());
    assert_eq!(
        found(named("ELEGOO", "PLA Sparkle", "Dark Gary", Some("#4A4A4A"))),
        gray
    );
    assert_eq!(
        found(named("ELEGOO", "PLA Sparkel", "Dark Gray", Some("#4A4A4A"))),
        gray
    );
    assert_eq!(
        found(named("ELEGOO", "Sparkel", "Gary", Some("#555759"))),
        gray,
        "near misses also count when one set of words holds the other"
    );
}

#[test]
fn a_near_miss_needs_a_close_hex() {
    let catalog = catalog();
    let found = |spool| catalog.matching_color(spool).expect("query");
    assert_eq!(
        found(named("ELEGOO", "PLA Sparkle", "Dark Gary", None)),
        None
    );
    assert_eq!(
        found(named("ELEGOO", "PLA Sparkle", "Dark Gary", Some("#FFFFFF"))),
        None
    );
}

#[test]
fn two_letters_apart_or_a_short_word_is_no_near_miss() {
    let catalog = catalog();
    let found = |spool| catalog.matching_color(spool).expect("query");
    assert_eq!(
        found(named("Bambu Lab", "PLA Basic", "Pink", Some("#A5DAC2"))),
        None,
        "Pink is two letters from Mint"
    );
    assert_eq!(
        found(named("Bambu Lab", "PLA Basic", "Rad", Some("#C12E1F"))),
        None,
        "Red and Rad are too short"
    );
}

#[test]
fn the_same_words_beat_a_near_miss() {
    let catalog = catalog();
    let found = |spool| catalog.matching_color(spool).expect("query");
    assert_eq!(
        found(named("Bambu Lab", "PLA Basic", "Mint", Some("#A5DAC4"))),
        Some(MINT.to_string()),
        "Mint is the spool's words, though Minty's hex is nearer"
    );
    assert_eq!(
        found(named("Bambu Lab", "PLA Basic", "Mintt", Some("#A5DAC4"))),
        Some(MINTY.to_string()),
        "among near misses the nearest hex wins"
    );
}
