//! What importing a file would do (#123, step 8), worked out without the database: the file's
//! counts, its filaments and their matches, values that differ, refills, places, and spools
//! already here. The files are small and invented; the catalog is the test catalog.

use std::collections::HashMap;

use filament::catalog::Catalog;
use filament::import::Source;
use filament::import::plan::AlreadyHere;
use filament::import::plan::By;
use filament::import::plan::HandAdded;
use filament::import::plan::Lookalike;
use filament::import::plan::Match;
use filament::import::plan::Placing;
use filament::import::plan::Preview;
use filament::import::plan::Reason;
use filament::import::plan::ReusableSpool;
use filament::import::plan::Value;
use filament::import::plan::YourPlace;
use filament::import::plan::Yours;
use filament::import::plan::preview;
use filament::import::read;
use rust_decimal::Decimal;
use uuid::Uuid;

const RED: &str = "0f6c2f6e-0001-4000-8000-000000000001";
const JADE: &str = "0f6c2f6e-0001-4000-8000-000000000002";
const MINT: &str = "43928319-ff9d-56d8-8c09-826fa9f8f23e";

const HEADER: &str = "short_code,brand,material,material_type,color,rgb,location,\
remaining_grams,filament_id,spool_spool_type,spool_empty_spool_weight,\
spool_preferred_nozzle_temp,spool_td_value,spool_purchase_price,spool_purchase_currency";

fn catalog() -> Catalog {
    Catalog::open(test_support::catalog())
        .expect("readable")
        .expect("a catalog")
}

/// The preview of a 3D Filament Profiles CSV of `rows` under [`HEADER`].
fn planned(rows: &[&str], yours: &Yours) -> Preview {
    let file = format!("{HEADER}\n{}\n", rows.join("\n"));
    let spools = read(Source::FilamentProfiles, file.as_bytes()).expect("spools");
    preview(Source::FilamentProfiles, &spools, &catalog(), yours).expect("preview")
}

fn grams(value: i64) -> Decimal {
    Decimal::from(value)
}

fn place(name: &str, kind: &str, spools: i64) -> YourPlace {
    YourPlace {
        id: Uuid::new_v5(&Uuid::NAMESPACE_OID, name.as_bytes()),
        code: name.to_uppercase().chars().take(3).collect(),
        name: name.to_string(),
        kind: kind.to_string(),
        spools,
    }
}

#[test]
fn the_file_step_counts_spools_filaments_used_up_and_prices() {
    let preview = planned(
        &[
            "a1,Acme,PLA,Matte,Moss,,,500,,,,,,10,eur",
            "a2,Acme,PLA,Matte,Moss,,Empty,0,,,,,,12,",
            "a3,Acme,PLA,Matte,Sand,,,500,,,,,,,",
            "a4,Acme,PLA,Matte,Sand,,,500,,,,,,9,USD",
            "a5,Acme,PLA,Matte,Sand,,,500,,,,,,9,EUR",
            "a6,Acme,PLA,Matte,Sand,,,0,,,,,,,",
        ],
        &Yours::default(),
    );
    let file = preview.file;
    assert_eq!(file.source, Source::FilamentProfiles);
    assert_eq!((file.spools, file.filaments, file.used_up), (6, 2, 2));
    assert_eq!(
        file.used_up_ids,
        ["a2", "a6"],
        "marked used up, or with nothing left, as the import leaves them out"
    );
    assert_eq!((file.prices.priced, file.prices.without_currency), (4, 1));
    assert_eq!(
        file.prices.currency.as_deref(),
        Some("EUR"),
        "the most common"
    );

    let tie = planned(
        &[
            "b1,Acme,PLA,Matte,Moss,,,500,,,,,,10,GBP",
            "b2,Acme,PLA,Matte,Moss,,,500,,,,,,10,USD",
        ],
        &Yours::default(),
    );
    assert_eq!(
        tie.file.prices.currency.as_deref(),
        Some("GBP"),
        "first on a tie"
    );
    let none = planned(
        &["c1,Acme,PLA,Matte,Moss,,,500,,,,,,10,"],
        &Yours::default(),
    );
    assert_eq!(none.file.prices.currency, None);
}

#[test]
fn spools_group_by_the_files_filament_id_else_by_their_names_ignoring_case_and_spaces() {
    let preview = planned(
        &[
            "a1,Acme,PLA,Matte,Moss,,,500,77,,,,,,",
            "a2,ACME,PLA,Mat te,moss,,,500,77,,,,,,",
            "a3,Acme,PLA,Matte,Moss,,,500,78,,,,,,",
            "b1,Acme,PLA,Silk,Gold,,,500,,,,,,,",
            "b2,acme,PLA,SILK,gold,,,500,,,,,,,",
            "b3,Acme,PLA,Silk,Gold (123),,,500,,,,,,,",
        ],
        &Yours::default(),
    );
    let groups: Vec<Vec<&str>> = preview
        .filaments
        .iter()
        .map(|filament| filament.source_ids.iter().map(String::as_str).collect())
        .collect();
    assert_eq!(
        groups,
        [vec!["a1", "a2"], vec!["a3"], vec!["b1", "b2"], vec!["b3"]],
        "the maker's color code tells b3 apart"
    );
    assert_eq!(preview.filaments[0].key, "file:77");
    assert_eq!(preview.filaments[0].spools, 2);
}

#[test]
fn each_filament_is_matched_by_code_by_names_offered_close_colors_or_kept_custom() {
    let preview = planned(
        &[
            "a1,Bambu Lab,PLA,Basic,Scarlet (10200),#C12E1F,,1000,,,,,,,",
            "a2,Bambu Lab,PLA,Basic,Jade White,#FFFFFF,,1000,,,,,,,",
            "a3,Bambu Lab,PLA,Basic,Mintt,#A5DAC2,,1000,,,,,,,",
            "a4,Bambu Lab,PLA,Basic,Lavender,#E0B0FF,,1000,,,,,,,",
            "a5,Acme,PLA,Matte,Moss,#556B2F,,1000,,,,,,,",
        ],
        &Yours::default(),
    );
    let found: Vec<&Match> = preview
        .filaments
        .iter()
        .map(|filament| &filament.found)
        .collect();
    let Match::Matched { color, by } = found[0] else {
        panic!("{:?}", found[0])
    };
    assert_eq!((color.id.as_str(), *by), (RED, By::MakerCode));
    let Match::Matched { color, by } = found[1] else {
        panic!("{:?}", found[1])
    };
    assert_eq!((color.id.as_str(), *by), (JADE, By::Names));
    assert_eq!(color.color.as_deref(), Some("Jade White"));
    let Match::Choose { colors } = found[2] else {
        panic!("{:?}", found[2])
    };
    let ids: Vec<&str> = colors.iter().map(|color| color.id.as_str()).collect();
    assert_eq!(ids, [MINT], "a near miss with a close hex is a choice");
    assert_eq!(
        found[3],
        &Match::FilamentOnly {
            filament_id: "bambu-pla-basic".to_string()
        }
    );
    assert_eq!(found[4], &Match::NotInCatalog);

    let summary = &preview.summary;
    assert_eq!((summary.matched_filaments, summary.matched_spools), (2, 2));
    assert_eq!(
        (summary.to_match_filaments, summary.to_match_spools),
        (3, 3)
    );
}

#[test]
fn values_that_differ_list_each_value_with_its_spools_and_preselect_the_most_common() {
    let preview = planned(
        &[
            "a1,Acme,PLA,Matte,Moss,,,500,7,,,220,,10,USD",
            "a2,Acme,PLA,Matte,Moss,,,400,7,,,230,0.5,11,USD",
            "a3,Acme,PLA,Matte,Moss,,,300,7,,,220.0,,12,USD",
            "b1,Acme,PLA,Silk,Gold,#E4BD68,,500,8,,,,,,",
            "b2,Acme,PLA,Silk,Gold,#C0A040,,500,8,,,,,,",
            "c1,Acme,PLA,Silk,Sand,,,500,9,,,215,,,",
        ],
        &Yours::default(),
    );
    assert_eq!(preview.differences.len(), 2, "{:?}", preview.differences);
    let moss = &preview.differences[0];
    assert_eq!(moss.filament, "file:7");
    let [nozzle] = moss.values.as_slice() else {
        panic!("only the nozzle differs, not TD one spool has, nor price: {moss:?}")
    };
    assert_eq!(nozzle.field, "nozzle_temp");
    let choices: Vec<(&Value, usize, Vec<&str>, bool)> = nozzle
        .choices
        .iter()
        .map(|c| {
            let ids = c.source_ids.iter().map(String::as_str).collect();
            (&c.value, c.spools, ids, c.preselected)
        })
        .collect();
    assert_eq!(
        choices,
        [
            (&Value::Number(grams(220)), 2, vec!["a1", "a3"], true),
            (&Value::Number(grams(230)), 1, vec!["a2"], false),
        ]
    );
    let gold = &preview.differences[1].values[0];
    assert_eq!(gold.field, "hex");
    assert!(
        gold.choices[0].preselected,
        "the first in the file on a tie"
    );
    assert_eq!(gold.choices[0].value, Value::Text("#E4BD68".to_string()));
}

#[test]
fn refills_are_grouped_by_empty_spool_weight_with_your_reusable_spools_of_that_weight() {
    let reusable = ReusableSpool {
        id: Uuid::from_u128(240),
        name: "Bambu reusable".to_string(),
        empty_grams: grams(240),
    };
    let yours = Yours {
        reusable_spools: vec![reusable.clone()],
        ..Yours::default()
    };
    let preview = planned(
        &[
            "a1,Acme,PLA,Matte,Moss,,,500,,Refill,226,,,,",
            "a2,Acme,PLA,Matte,Moss,,,500,,Refill,240,,,,",
            "a3,Acme,PLA,Matte,Moss,,,500,,Refill,240.0,,,,",
            "a4,Acme,PLA,Matte,Moss,,,500,,Plastic,240,,,,",
            "a5,Acme,PLA,Matte,Moss,,,500,,Refill,,,,,",
        ],
        &yours,
    );
    let weights: Vec<(Option<Decimal>, usize, usize)> = preview
        .refills
        .iter()
        .map(|w| (w.empty_grams, w.refills, w.reusable_spools.len()))
        .collect();
    assert_eq!(
        weights,
        [
            (Some(grams(240)), 2, 1),
            (Some(grams(226)), 1, 0),
            (None, 1, 0)
        ]
    );
    assert_eq!(preview.refills[0].reusable_spools, [reusable]);
    assert_eq!(preview.refills[0].source_ids, ["a2", "a3"]);
}

#[test]
fn locations_are_your_places_close_ones_new_ones_or_on_a_printer() {
    let rack = place("Rack A", "shelf", 3);
    let cabinet = place("Dry Cabinet", "cabinet", 5);
    let yours = Yours {
        places: vec![
            rack.clone(),
            cabinet.clone(),
            place("Bookshelf", "shelf", 5),
            place("H3C AMS 1", "ams", 4),
        ],
        printers: vec!["H3C".to_string()],
        ..Yours::default()
    };
    let preview = planned(
        &[
            "a1,Acme,PLA,Matte,Moss,,Shelf: rack a,500,,,,,,,",
            "a2,Acme,PLA,Matte,Moss,,Shelf: RackA,500,,,,,,,",
            "a3,Acme,PLA,Matte,Moss,,Shelf: Cabinet Dry,500,,,,,,,",
            "a4,Acme,PLA,Matte,Moss,,Shelf: Rakc A,500,,,,,,,",
            "a5,Acme,PLA,Matte,Moss,,Shelf: Garage,500,,,,,,,",
            "a6,Acme,PLA,Matte,Moss,,Shelf: h3c ams 1,500,,,,,,,",
            "a7,Acme,PLA,Matte,Moss,,Shelf: H3C left,500,,,,,,,",
            "a8,Acme,PLA,Matte,Moss,,Shelf: AMS lite,500,,,,,,,",
            "a9,Acme,PLA,Matte,Moss,,Shelf,500,,,,,,,",
            "a10,Acme,PLA,Matte,Moss,,,500,,,,,,,",
        ],
        &yours,
    );
    let places = &preview.places;
    let seen: Vec<(&str, usize, &Placing)> = places
        .locations
        .iter()
        .map(|l| (l.text.as_str(), l.spools, &l.placing))
        .collect();
    let close = |p: &YourPlace| Placing::Close {
        places: vec![p.into()],
    };
    assert_eq!(
        seen,
        [
            (
                "rack a",
                2,
                &Placing::Yours {
                    place: (&rack).into()
                }
            ),
            ("Cabinet Dry", 1, &close(&cabinet)),
            ("Rakc A", 1, &close(&rack)),
            ("Garage", 1, &Placing::New),
            ("h3c ams 1", 1, &Placing::OnPrinter),
            ("H3C left", 1, &Placing::OnPrinter),
            ("AMS lite", 1, &Placing::OnPrinter),
        ]
    );
    assert_eq!(places.not_placed, 2);
    let destination = places.printer_destination.as_ref().expect("a destination");
    assert_eq!(
        destination.id, cabinet.id,
        "the first shelf or cabinet of the most spools"
    );
    let summary = &preview.summary;
    assert_eq!(summary.places, 7);
    assert_eq!(summary.places_to_check, 2);
    assert_eq!(summary.places_to_create, 1);
    assert_eq!(summary.places_on_printer, 3);
    assert_eq!(summary.not_placed, 2);
}

#[test]
fn printer_spools_have_no_destination_when_no_shelf_or_cabinet_holds_a_spool() {
    let yours = Yours {
        places: vec![place("Rack A", "shelf", 0), place("Dryer", "dryer", 4)],
        ..Yours::default()
    };
    let preview = planned(&["a1,Acme,PLA,Matte,Moss,,Shelf: AMS 1,500,,,,,,,"], &yours);
    assert_eq!(preview.places.printer_destination, None);
}

#[test]
fn spools_imported_before_or_tagged_already_are_skipped_and_hand_added_lookalikes_flagged() {
    let yours = Yours {
        imported: HashMap::from([("a1".to_string(), "MPRT2".to_string())]),
        tags: HashMap::from([("04A1B2C3".to_string(), "TAGG5".to_string())]),
        hand_added: vec![
            HandAdded {
                code: "HAND3".into(),
                color_id: RED.to_string(),
                starting_grams: grams(1000),
                remaining_grams: grams(640),
            },
            HandAdded {
                code: "HAND4".into(),
                color_id: JADE.to_string(),
                starting_grams: grams(1000),
                remaining_grams: grams(640),
            },
        ],
        ..Yours::default()
    };
    let file = r##"[
        {"short_code": "a1", "brand": "Bambu Lab", "material": "PLA", "material_type": "Basic", "color": "Red", "location": "Shelf: Rack"},
        {"short_code": "a2", "brand": "Bambu Lab", "material": "PLA", "material_type": "Basic", "color": "Red", "other_tag_ids": "04:a1:b2:c3"},
        {"short_code": "a3", "brand": "Bambu Lab", "material": "PLA", "material_type": "Basic", "color": "Red (10200)", "remaining_grams": 640},
        {"short_code": "a4", "brand": "Bambu Lab", "material": "PLA", "material_type": "Basic", "color": "Red (10200)", "remaining_grams": 300}
    ]"##;
    let spools = read(Source::FilamentProfiles, file.as_bytes()).expect("spools");
    let preview = preview(Source::FilamentProfiles, &spools, &catalog(), &yours).expect("preview");
    assert_eq!(
        preview.already_here,
        [
            AlreadyHere {
                source_id: "a1".into(),
                code: "MPRT2".into(),
                reason: Reason::Imported
            },
            AlreadyHere {
                source_id: "a2".into(),
                code: "TAGG5".into(),
                reason: Reason::Tag
            },
        ]
    );
    let kept: Vec<&String> = preview
        .filaments
        .iter()
        .flat_map(|f| &f.source_ids)
        .collect();
    assert_eq!(kept, ["a3", "a4"], "skipped spools are not matched");
    assert!(preview.places.locations.is_empty(), "nor placed");
    let [duplicate] = preview.likely_duplicates.as_slice() else {
        panic!("{:?}", preview.likely_duplicates)
    };
    assert_eq!(
        (duplicate.source_id.as_str(), duplicate.yours.as_slice()),
        (
            "a3",
            &[Lookalike {
                code: "HAND3".into(),
                grams: grams(640)
            }][..]
        ),
        "it shares what is left with HAND3"
    );
    assert_eq!(
        (
            preview.summary.already_here,
            preview.summary.likely_duplicates
        ),
        (2, 1)
    );
    assert_eq!(preview.file.spools, 4, "the file's counts include them");
}

#[test]
fn each_lookalike_keeps_the_weight_it_shares() {
    let hand_added = |code: &str, starting: i64, remaining: i64| HandAdded {
        code: code.into(),
        color_id: RED.to_string(),
        starting_grams: grams(starting),
        remaining_grams: grams(remaining),
    };
    let yours = Yours {
        hand_added: vec![
            hand_added("HAND3", 1000, 300),
            hand_added("HAND4", 750, 500),
        ],
        ..Yours::default()
    };
    let file = r##"[
        {"short_code": "a1", "brand": "Bambu Lab", "material": "PLA", "material_type": "Basic",
         "color": "Red (10200)", "remaining_grams": 500}
    ]"##;
    let mut spools = read(Source::FilamentProfiles, file.as_bytes()).expect("spools");
    spools[0].net_weight_grams = Some(grams(1000));
    let preview = preview(Source::FilamentProfiles, &spools, &catalog(), &yours).expect("preview");
    let [duplicate] = preview.likely_duplicates.as_slice() else {
        panic!("{:?}", preview.likely_duplicates)
    };
    assert_eq!(
        duplicate.yours,
        [
            Lookalike {
                code: "HAND3".into(),
                grams: grams(1000)
            },
            Lookalike {
                code: "HAND4".into(),
                grams: grams(500)
            },
        ],
        "HAND3 started with the file's net weight; HAND4 has as much left"
    );
}
