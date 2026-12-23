//! Reading a 3D Filament Profiles My Spools export, CSV or JSON, into spools to import. The
//! fixtures are invented.

use chrono::NaiveDate;
use filament::import::Fault;
use filament::import::ImportedSpool;
use filament::import::Source;
use filament::import::read;
use filament::spool::BoughtAs;
use rust_decimal::Decimal;

const HEADER: &str = "short_code,brand,material,material_type,color,rgb,td_value,notes,location,\
remaining_grams,empty_spool_weight,filament_id,spool_url,updated_at,spool_td_value,\
spool_spool_type,spool_purchase_date,spool_purchase_link,spool_purchase_notes,\
spool_purchase_price,spool_last_dried_date,spool_empty_spool_weight,spool_preferred_bed_temp,\
spool_preferred_nozzle_temp,spool_k_value,spool_flow_ratio,spool_purchase_currency";

fn spools(file: &str) -> Vec<ImportedSpool> {
    read(Source::FilamentProfiles, file.as_bytes()).expect("spools")
}

fn refusal(file: &str) -> String {
    read(Source::FilamentProfiles, file.as_bytes())
        .expect_err("refused")
        .to_string()
}

fn fault(file: &str) -> Fault {
    read(Source::FilamentProfiles, file.as_bytes())
        .expect_err("refused")
        .fault()
}

fn grams(value: i64) -> Option<Decimal> {
    Some(Decimal::from(value))
}

fn decimal(value: &str) -> Option<Decimal> {
    Some(value.parse().expect("decimal"))
}

fn one_csv_spool() -> ImportedSpool {
    let file = format!(
        "{HEADER}\nqzkxwvbnm,Bambu Lab,PLA,Basic,Jade White (10100),#FFFFFF,0.5,Left by the \
         door,Shelf: Rack A,812,250,1234,https://example.test/s/qzkxwvbnm,\
         2026-10-01T08:30:00.123+00:00,0.7,Plastic,2026-03-14,https://shop.example.test/o/1,\
         Bundle of four,19.99,2026-09-02,180,60,220,0.02,0.98,USD\n"
    );
    let [spool] = spools(&file).try_into().expect("one spool");
    spool
}

#[test]
fn a_spool_from_the_csv_keeps_its_own_values_over_its_filaments() {
    let spool = one_csv_spool();
    assert_eq!(spool.source_id, "qzkxwvbnm");
    assert_eq!(spool.filament_source_id.as_deref(), Some("1234"));
    assert_eq!(spool.brand.as_deref(), Some("Bambu Lab"));
    assert_eq!(spool.product.as_deref(), Some("PLA Basic"));
    assert_eq!(spool.material.as_deref(), Some("PLA"));
    assert_eq!(spool.color_name.as_deref(), Some("Jade White"));
    assert_eq!(spool.maker_color_code.as_deref(), Some("10100"));
    assert_eq!(spool.hexes, ["#FFFFFF"]);
    assert_eq!(spool.td, decimal("0.7"));
    assert_eq!(spool.remaining_grams, grams(812));
    assert_eq!(spool.empty_spool_weight_grams, grams(180));
    assert_eq!(spool.net_weight_grams, None);
    assert_eq!(spool.bought_as, Some(BoughtAs::Spool));
    assert_eq!(spool.location.as_deref(), Some("Rack A"));
    assert!(!spool.used_up);
}

#[test]
fn a_spool_from_the_csv_keeps_its_purchase_and_calibration() {
    let spool = one_csv_spool();
    assert_eq!(spool.price, decimal("19.99"));
    assert_eq!(spool.currency.as_deref(), Some("USD"));
    assert_eq!(spool.bought_on, NaiveDate::from_ymd_opt(2026, 3, 14));
    assert_eq!(
        spool.purchase_link.as_deref(),
        Some("https://shop.example.test/o/1")
    );
    assert_eq!(spool.purchase_notes.as_deref(), Some("Bundle of four"));
    assert_eq!(spool.notes.as_deref(), Some("Left by the door"));
    assert_eq!(spool.last_dried_on, NaiveDate::from_ymd_opt(2026, 9, 2));
    assert_eq!(spool.bed_temp, grams(60));
    assert_eq!(spool.nozzle_temp, grams(220));
    assert_eq!(spool.pressure_advance, decimal("0.02"));
    assert_eq!(spool.flow_ratio, decimal("0.98"));
    assert!(spool.tag_uids.is_empty());
    assert!(spool.extra.is_empty(), "{:?}", spool.extra);
}

#[test]
fn without_its_own_values_a_spool_takes_its_filaments() {
    let file = format!(
        "{HEADER}\nabcdefghi,Elegoo,PLA+,PLA,Red,#C0392B,1.2,,,1000,155,77,,,,,,,,,,,,,,,\n"
    );
    let [spool] = spools(&file).try_into().expect("one spool");
    assert_eq!(spool.td, decimal("1.2"));
    assert_eq!(spool.empty_spool_weight_grams, grams(155));
    assert_eq!(spool.color_name.as_deref(), Some("Red"));
    assert_eq!(spool.maker_color_code, None);
    assert_eq!(spool.bought_as, None);
    assert_eq!(spool.location, None);
    assert_eq!(spool.bought_on, None);
}

#[test]
fn shelf_alone_is_no_place_empty_is_used_up_and_other_text_is_kept() {
    let rows = [
        "aaaaaaaaa,Sunlu,PETG,PETG,Grey,#808080,,,Shelf,900,,1,,,,Cardboard,,,,,,,,,,,",
        "bbbbbbbbb,Sunlu,PETG,PETG,Grey,#808080,,,Empty,0,,1,,,,Refill,,,,,,,,,,,",
        "ccccccccc,Sunlu,PETG,PETG,Grey,#808080,,,  X1C AMS 2  ,450,,1,,,,Plastic,,,,,,,,,,,",
        "ddddddddd,Sunlu,PETG,PETG,Grey,#808080,,,Shelf:   ,450,,1,,,,,,,,,,,,,,,",
    ];
    let file = format!("{HEADER}\n{}\n", rows.join("\n"));
    let read = spools(&file);
    let places: Vec<_> = read
        .iter()
        .map(|spool| (spool.location.as_deref(), spool.used_up, spool.bought_as))
        .collect();
    assert_eq!(
        places,
        [
            (None, false, Some(BoughtAs::Cardboard)),
            (None, true, Some(BoughtAs::Refill)),
            (Some("X1C AMS 2"), false, Some(BoughtAs::Spool)),
            (None, false, None),
        ]
    );
    assert_eq!(read[1].remaining_grams, Some(Decimal::ZERO));
}

#[test]
fn a_multi_color_spool_keeps_every_hex_in_order() {
    let file = format!(
        "{HEADER}\nmmmmmmmmm,Polymaker,PLA,Silk,Rainbow,\"#ff0000,#00FF00,#0000ff\",,,,1000,,\
         9,,,,,,,,,,,,,,,\n"
    );
    let [spool] = spools(&file).try_into().expect("one spool");
    assert_eq!(spool.hexes, ["#FF0000", "#00FF00", "#0000FF"]);
}

#[test]
fn an_older_export_with_a_uuid_id_a_bom_and_no_filament_id_is_read() {
    let file = "\u{FEFF}id,brand,material,material_type,color,rgb,td_value,notes,location,\
                remaining_grams,empty_spool_weight\n\
                3f2b8c1e-0000-4000-8000-00000000000a,Prusament,PETG,PETG,Galaxy Black,#1B1B1B,,,\
                Shelf: Top,640,200\n";
    let [spool] = spools(file).try_into().expect("one spool");
    assert_eq!(spool.source_id, "3f2b8c1e-0000-4000-8000-00000000000a");
    assert_eq!(spool.filament_source_id, None);
    assert_eq!(spool.brand.as_deref(), Some("Prusament"));
    assert_eq!(spool.location.as_deref(), Some("Top"));
    assert_eq!(spool.remaining_grams, grams(640));
}

#[test]
fn the_json_export_reads_like_the_csv_with_its_tags_and_ids() {
    let file = r##"{"as_of": "2026-12-01T00:00:00Z", "data": [{
        "short_code": "jsonspool", "filament_id": 42, "bambu_filament_id": "GFA00",
        "external_id": "spoolease:7", "brand": "Bambu Lab", "material": "PLA",
        "material_type": "Matte", "color": "Charcoal (11101)", "rgb": "#000000",
        "td_value": null, "notes": "", "location": "Shelf: Dry box", "remaining_grams": 700,
        "empty_spool_weight": 250, "spool_url": "https://example.test/s/jsonspool",
        "updated_at": "2026-11-30T10:00:00+00:00", "other_tag_ids": ["04A1B2C3D4E5F6", "1A2B3C4D"],
        "spool_properties": {"purchase_date": "2026-02-01", "last_dried_date": null,
            "nozzle_temp": 215, "flow_ratio": 0.97, "spool_type": "Refill",
            "bambu_tag_uid": "1A2B3C4D"}
    }]}"##;
    let [spool] = spools(file).try_into().expect("one spool");
    assert_eq!(spool.source_id, "jsonspool");
    assert_eq!(spool.filament_source_id.as_deref(), Some("42"));
    assert_eq!(spool.bambu_filament_id.as_deref(), Some("GFA00"));
    assert_eq!(spool.color_name.as_deref(), Some("Charcoal"));
    assert_eq!(spool.maker_color_code.as_deref(), Some("11101"));
    assert_eq!(spool.location.as_deref(), Some("Dry box"));
    assert_eq!(spool.remaining_grams, grams(700));
    assert_eq!(spool.bought_on, NaiveDate::from_ymd_opt(2026, 2, 1));
    assert_eq!(spool.nozzle_temp, grams(215));
    assert_eq!(spool.flow_ratio, decimal("0.97"));
    assert_eq!(spool.bought_as, Some(BoughtAs::Refill));
    assert_eq!(spool.tag_uids, ["04A1B2C3D4E5F6", "1A2B3C4D"]);
    assert_eq!(
        spool.extra,
        [("External ID".to_string(), "spoolease:7".to_string())]
    );
}

#[test]
fn a_bare_json_list_is_read_and_an_empty_one_has_no_spools() {
    let file = r#"[{"short_code": "s1", "brand": "Overture", "color": "White"}]"#;
    assert_eq!(spools(file)[0].source_id, "s1");
    assert!(spools(" [] ").is_empty());
}

#[test]
fn a_value_with_no_field_of_its_own_is_kept_with_a_label() {
    let file = "short_code,brand,color,spool_spool_type,storage_bin\n\
                s1,Overture,White,Spool with handle,B4\n";
    let [spool] = spools(file).try_into().expect("one spool");
    assert_eq!(spool.bought_as, None);
    assert_eq!(
        spool.extra,
        [
            ("Spool type".to_string(), "Spool with handle".to_string()),
            ("Storage bin".to_string(), "B4".to_string()),
        ]
    );
}

#[test]
fn a_json_spool_keeps_its_other_values_in_file_order() {
    let file = r#"[{"short_code": "s1", "brand": "B", "color": "C", "z_note": "first", "a_note": "second"}]"#;
    let [spool] = spools(file).try_into().expect("one spool");
    assert_eq!(
        spool.extra,
        [
            ("Z note".to_string(), "first".to_string()),
            ("A note".to_string(), "second".to_string()),
        ]
    );
}

#[test]
fn a_json_spools_own_temperatures_win_over_its_filaments() {
    let file = r#"[{"short_code": "s1", "brand": "B", "color": "C",
        "preferred_nozzle_temp": 220, "preferred_bed_temp": 60,
        "spool_properties": {"nozzle_temp": 205, "bed_temp": 55}}]"#;
    let [spool] = spools(file).try_into().expect("one spool");
    assert_eq!(spool.nozzle_temp, grams(205));
    assert_eq!(spool.bed_temp, grams(55));
}

#[test]
fn a_spool_with_no_color_and_a_blank_tag_reads() {
    let file = r#"[{"short_code": "s1", "brand": "B", "color": "", "other_tag_ids": ["04A1", null, "04B2"]}]"#;
    let [spool] = spools(file).try_into().expect("one spool");
    assert_eq!(spool.color_name, None);
    assert_eq!(spool.maker_color_code, None);
    assert_eq!(spool.tag_uids, ["04A1", "04B2"]);
}

#[test]
fn a_hex_with_an_alpha_channel_loses_it_only_when_every_digit_reads() {
    let file = |rgb: &str| format!("short_code,brand,color,rgb\ns1,B,C,{rgb}\n");
    assert_eq!(spools(&file("#112233FF"))[0].hexes, ["#112233"]);
    assert_eq!(
        refusal(&file("#112233ZZ")),
        "Row 2: rgb \"#112233ZZ\" is not a hex color."
    );
}

#[test]
fn a_number_date_or_hex_that_does_not_read_is_refused_naming_the_row() {
    let good = "s1,Overture,White,#FFFFFF,100,2026-01-01";
    let header = "short_code,brand,color,rgb,remaining_grams,spool_purchase_date";
    let file = |bad: &str| format!("{header}\n{good}\n{bad}\n");
    assert_eq!(
        refusal(&file("s2,Overture,White,#FFFFFF,abc,2026-01-01")),
        "Row 3: remaining_grams \"abc\" is not a number."
    );
    assert_eq!(
        refusal(&file("s2,Overture,White,#FFFFFF,100,14/03/2026")),
        "Row 3: spool_purchase_date \"14/03/2026\" is not a date."
    );
    assert_eq!(
        refusal(&file("s2,Overture,White,#FFFFF,100,2026-01-01")),
        "Row 3: rgb \"#FFFFF\" is not a hex color."
    );
    assert_eq!(
        refusal(r#"[{"short_code": "s1", "brand": "B", "color": "C", "remaining_grams": "lots"}]"#),
        "Spool 1: remaining_grams \"lots\" is not a number."
    );
}

#[test]
fn a_file_that_is_not_a_my_spools_export_is_refused() {
    let spoolman = "comment,filament.id,filament.name,id,used_weight\n,1,PLA,1,10\n";
    assert_eq!(fault(spoolman), Fault::NotThisExport);
    assert_eq!(fault("hello\nworld\n"), Fault::NotThisExport);
    assert_eq!(fault("{\"spools\": 3}"), Fault::NotAList);
    assert_eq!(fault("[1, 2]"), Fault::NotAList);
    assert_eq!(fault("{not json"), Fault::NotAList);
    assert_eq!(refusal("  \n "), "The file is empty.");
    assert_eq!(
        refusal("short_code,brand,color\n,Overture,White\n"),
        "Row 2: the spool has no short_code or id."
    );
    assert_eq!(
        refusal("short_code,brand,color\ns1,Overture,White,extra\n"),
        "Row 2: it has more values than the file has columns."
    );
}

#[test]
fn a_csv_that_is_not_text_is_refused_naming_the_row() {
    let file = b"short_code,brand,color\ns1,Overture,White\ns2,\xff\xfe,White\n";
    let refused = read(Source::FilamentProfiles, file).expect_err("refused");
    assert_eq!(refused.message(), "Row 3: the file does not read as CSV.");
}

#[test]
fn the_product_is_the_plastic_and_the_makers_line_of_it() {
    let file = r##"[
        {"short_code": "a", "brand": "Acme", "material": "PETG", "material_type": "PETG-CF", "color": "Black"},
        {"short_code": "b", "brand": "Acme", "material": "PLA", "color": "Black"},
        {"short_code": "c", "brand": "Acme", "material_type": "Silk", "color": "Black"},
        {"short_code": "d", "brand": "Acme", "material": "PA", "material_type": "Sparkle", "color": "Black"},
        {"short_code": "e", "brand": "Acme", "material": "PLA+", "material_type": "PLA+ Matte", "color": "Black"},
        {"short_code": "f", "brand": "Acme", "material": "PLA+", "material_type": "PLA Matte", "color": "Black"}
    ]"##;
    let products: Vec<Option<String>> = spools(file).into_iter().map(|s| s.product).collect();
    assert_eq!(
        products,
        [
            Some("PETG-CF".into()),
            Some("PLA".into()),
            Some("Silk".into()),
            Some("PA Sparkle".into()),
            Some("PLA+ Matte".into()),
            Some("PLA+ PLA Matte".into())
        ]
    );
}

#[test]
fn two_spools_with_the_same_id_are_refused_naming_both() {
    let file = r#"[
        {"short_code": "a1", "brand": "Acme", "color": "Moss", "filament_id": "f1"},
        {"short_code": "b2", "brand": "Acme", "color": "Moss", "filament_id": "f1"},
        {"short_code": "a1", "brand": "Acme", "color": "White", "filament_id": "f2"}
    ]"#;
    assert_eq!(
        refusal(file),
        "Spool 1 and Spool 3 have the same id, a1. Each spool in the file needs its own."
    );
}
