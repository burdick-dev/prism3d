//! Reading a Spoolman spool export, CSV or JSON, into spools to import. The fixtures are invented,
//! in the shape Spoolman's `GET /api/v1/export/spools` writes: flat keys in sorted order, `None`
//! as a blank cell, and each extra field's value as JSON.

use filament::import::ImportedSpool;
use filament::import::MAX_FILE;
use filament::import::MAX_SPOOLS;
use filament::import::Source;
use filament::import::read;
use rust_decimal::Decimal;

const HEADER: &str = "archived,comment,extra.bought_at,extra.nozzle,filament.color_hex,\
filament.density,filament.diameter,filament.id,filament.material,filament.multi_color_hexes,\
filament.name,filament.price,filament.registered,filament.settings_bed_temp,\
filament.settings_extruder_temp,filament.spool_weight,filament.vendor.empty_spool_weight,\
filament.vendor.id,filament.vendor.name,filament.vendor_id,filament.weight,filament_id,\
first_used,id,initial_weight,last_used,location,lot_nr,price,registered,spool_weight,tags,\
used_weight";

fn spools(file: &str) -> Vec<ImportedSpool> {
    read(Source::Spoolman, file.as_bytes()).expect("spools")
}

fn refusal(file: &str) -> String {
    read(Source::Spoolman, file.as_bytes())
        .expect_err("refused")
        .to_string()
}

fn grams(value: i64) -> Option<Decimal> {
    Some(Decimal::from(value))
}

fn pairs(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    pairs
        .iter()
        .map(|(label, value)| (label.to_string(), value.to_string()))
        .collect()
}

fn one_csv_spool() -> ImportedSpool {
    let file = format!(
        "{HEADER}\nFalse,'=1+1 is not a formula,\"\"\"Shop A\"\"\",0.6,#1a2B3c,1.24,1.75,\
         3,PLA,,Matte Black,22.5,2024-01-01 09:00:00,60,215,240,230,1,Acme,1,750.0,3,\
         2024-05-02 10:00:00,17,1000.0,2024-06-01 18:30:00.250000,'-Top shelf,L-42,,\
         2024-05-01 12:00:00,,04a1b2c3d4e5f6,250.5\n"
    );
    let [spool] = spools(&file).try_into().expect("one spool");
    spool
}

#[test]
fn a_spool_from_the_csv_has_its_filament_its_maker_and_what_is_left() {
    let spool = one_csv_spool();
    assert_eq!(spool.source_id, "17");
    assert_eq!(spool.filament_source_id.as_deref(), Some("3"));
    assert_eq!(spool.brand.as_deref(), Some("Acme"));
    assert_eq!(spool.product.as_deref(), Some("Matte Black"));
    assert_eq!(spool.material.as_deref(), Some("PLA"));
    assert_eq!(spool.hexes, ["#1A2B3C"]);
    assert_eq!(spool.diameter_mm, Some("1.75".parse().expect("diameter")));
    assert_eq!(spool.density, Some("1.24".parse().expect("density")));
    assert_eq!(spool.net_weight_grams, grams(1000));
    assert_eq!(spool.remaining_grams, Some("749.5".parse().expect("left")));
    assert_eq!(spool.empty_spool_weight_grams, grams(240));
    assert_eq!(spool.price, Some("22.5".parse().expect("price")));
    assert_eq!(spool.currency, None);
    assert_eq!(spool.bought_on, None);
}

#[test]
fn a_csv_spool_loses_the_formula_quote_and_keeps_its_other_values_with_labels() {
    let spool = one_csv_spool();
    assert_eq!(spool.location.as_deref(), Some("-Top shelf"));
    assert_eq!(spool.notes.as_deref(), Some("=1+1 is not a formula"));
    assert_eq!(spool.lot.as_deref(), Some("L-42"));
    assert_eq!(spool.bed_temp, grams(60));
    assert_eq!(spool.nozzle_temp, grams(215));
    assert_eq!(spool.tag_uids, ["04a1b2c3d4e5f6"]);
    assert!(!spool.used_up);
    assert_eq!(
        spool.extra,
        pairs(&[
            ("Bought at", "Shop A"),
            ("Nozzle", "0.6"),
            ("First used", "2024-05-02 10:00:00"),
            ("Last used", "2024-06-01 18:30:00.250000"),
            ("Registered", "2024-05-01 12:00:00"),
        ])
    );
}

#[test]
fn an_archived_spool_comes_in_used_up() {
    let file = format!(
        "{HEADER}\nTrue,,,,000000,,1.75,3,PLA,,Black,,,,,,,1,Acme,1,1000,3,,18,,,,,,\
         2024-05-01 12:00:00,,,1000\n"
    );
    let [spool] = spools(&file).try_into().expect("one spool");
    assert!(spool.used_up);
    assert_eq!(spool.remaining_grams, Some(Decimal::ZERO));
    assert_eq!(spool.hexes, ["#000000"]);
}

#[test]
fn without_an_initial_weight_what_is_left_comes_from_the_filaments_weight() {
    let file = format!("{HEADER}\n,,,,,,1.75,3,PETG,,Clear,,,,,,,1,Acme,1,750,3,,19,,,,,,,,,100\n");
    let [spool] = spools(&file).try_into().expect("one spool");
    assert_eq!(spool.net_weight_grams, grams(750));
    assert_eq!(spool.remaining_grams, grams(650));
}

#[test]
fn the_json_export_reads_like_the_csv() {
    let file = r##"[{"archived": false, "comment": "'=kept as written", "extra.bought_at": "\"Shop B\"",
        "extra.empty": "null", "extra.bin": "B4 (not JSON)", "filament.color_hex": null, "filament.diameter": 1.75,
        "filament.extra.drying": "{\"hours\": 6}", "filament.id": 5, "filament.material": "PETG",
        "filament.multi_color_direction": "coaxial", "filament.multi_color_hexes": "FF0000,00ff00",
        "filament.name": "Dual Silk", "filament.price": 30.0, "filament.spool_weight": null,
        "filament.vendor.empty_spool_weight": 210.0, "filament.vendor.name": "Acme",
        "filament.weight": 1000.0, "id": 20, "initial_weight": null, "location": null,
        "price": null, "remaining_weight": 512.25, "spool_weight": null, "tags": "AA11,BB22",
        "used_weight": 400.0}]"##;
    let [spool] = spools(file).try_into().expect("one spool");
    assert_eq!(spool.source_id, "20");
    assert_eq!(spool.hexes, ["#FF0000", "#00FF00"]);
    assert_eq!(spool.remaining_grams, Some("512.25".parse().expect("left")));
    assert_eq!(spool.net_weight_grams, grams(1000));
    assert_eq!(spool.empty_spool_weight_grams, grams(210));
    assert_eq!(spool.price, grams(30));
    assert_eq!(spool.notes.as_deref(), Some("'=kept as written"));
    assert_eq!(spool.location, None);
    assert_eq!(spool.tag_uids, ["AA11", "BB22"]);
    let mut extra = spool.extra;
    extra.sort();
    assert_eq!(
        extra,
        pairs(&[
            ("Bin", "B4 (not JSON)"),
            ("Bought at", "Shop B"),
            ("Drying", "{\"hours\":6}"),
            ("Filament multi color direction", "coaxial"),
        ])
    );
}

#[test]
fn a_number_or_hex_that_does_not_read_is_refused_naming_the_row() {
    let good = ",,,,,,1.75,3,PLA,,Black,,,,,,,1,Acme,1,1000,3,,1,,,,,,,,,10";
    let bad = ",,,,,,1.75,3,PLA,,Black,,,,,,,1,Acme,1,1000,3,,2,,,,,,,,,ten";
    assert_eq!(
        refusal(&format!("{HEADER}\n{good}\n{bad}\n")),
        "Row 3: used_weight \"ten\" is not a number."
    );
    assert_eq!(
        refusal(r##"[{"id": 1, "used_weight": 1, "filament.color_hex": "#12345"}]"##),
        "Spool 1: filament.color_hex \"#12345\" is not a hex color."
    );
    assert_eq!(
        refusal(r#"[{"id": 1, "used_weight": 1, "filament.id": 2, "archived": "maybe"}]"#),
        "Spool 1: archived \"maybe\" is not yes or no."
    );
}

#[test]
fn a_file_that_is_not_a_spoolman_export_is_refused() {
    let profiles = "short_code,brand,color\ns1,Overture,White\n";
    assert!(refusal(profiles).contains("not a spool export from Spoolman"));
    assert!(refusal(r#"[{"short_code": "s1"}]"#).contains("not a spool export from Spoolman"));
    assert!(refusal("[").contains("not a list of spools exported from Spoolman"));
    assert!(spools("[]").is_empty());
    assert_eq!(
        refusal(r#"[{"id": " ", "used_weight": 1, "filament.id": 2}]"#),
        "Spool 1: the spool has no id."
    );
}

#[test]
fn a_used_weight_too_large_to_take_away_is_refused_naming_the_row() {
    let file = r#"[{"id": 1, "filament.id": 2, "used_weight": -1,
        "initial_weight": "79228162514264337593543950335"}]"#;
    assert_eq!(
        refusal(file),
        "Spool 1: used_weight -1 cannot be taken from 79228162514264337593543950335."
    );
}

#[test]
fn a_file_too_large_or_with_too_many_spools_is_refused_before_it_is_read() {
    let large = format!("[{}]", " ".repeat(MAX_FILE));
    assert!(refusal(&large).contains("too large to be a spool export"));

    let spool = r#"{"id": 1, "used_weight": 1}"#;
    let list = format!("[{}]", vec![spool; MAX_SPOOLS + 1].join(","));
    assert!(refusal(&list).contains(&format!("more than {MAX_SPOOLS} spools")));

    let row = "1,1";
    let rows = vec![row; MAX_SPOOLS + 1].join("\n");
    assert!(
        refusal(&format!("id,used_weight\n{rows}\n"))
            .contains(&format!("more than {MAX_SPOOLS} spools"))
    );
}

#[test]
fn two_rows_with_the_same_id_are_refused_naming_both() {
    let file = "id,used_weight,filament.id\n7,10,1\n7,20,2\n";
    assert_eq!(
        refusal(file),
        "Row 2 and Row 3 have the same id, 7. Each spool in the file needs its own."
    );
}
