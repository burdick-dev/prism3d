//! The import (#123, step 8): the preview's file sent again with
//! the person's choices stores every spool, shelf and reusable spool type in one transaction, or
//! nothing. The files are small and invented.

use crate::support;

use std::{collections::HashMap, time::Duration};

use filament::import::Source;
use filament::import::read;
use filament_service::Database;
use serde_json::Value;
use serde_json::json;
use support::BASIC_RED;
use support::Service;
use support::kinds;
use support::service;
use uuid::Uuid;

const IMPORT: &str = "/api/filament/import";
const PREVIEW: &str = "/api/filament/import/preview";
const JADE_WHITE: &str = "0f6c2f6e-0001-4000-8000-000000000002";

#[tokio::test]
async fn a_filament_chosen_not_to_import_leaves_all_its_spools_out() {
    let service = service().await;
    let file = r##"[
        {"short_code": "w1", "brand": "Acme", "material": "PLA", "material_type": "Silk",
         "color": "White", "rgb": "#FAFAFA"},
        {"short_code": "w2", "brand": "Acme", "material": "PLA", "material_type": "Silk",
         "color": "White", "rgb": "#FAFAFA"},
        {"short_code": "g1", "brand": "Acme", "material": "PLA", "material_type": "Matte",
         "color": "Grey", "rgb": "#808080"}
    ]"##;
    let shown = preview(&service, file).await;
    let white = key(&shown, "w1");

    let choices = json!({ "filaments": { white.clone(): { "skip": true } } });
    let (status, added) = import(&service, file, choices).await;
    assert_eq!(status, 201, "{added}");
    assert_eq!(
        (&added["codes"], &added["skipped"]),
        (&json!([service.code(1).await]), &json!(2))
    );
    assert_eq!(spools(&service).await[0]["source_id"], "g1");

    let (status, body) = import(
        &service,
        file,
        json!({ "filaments": { white: { "skip": false } } }),
    )
    .await;
    assert_eq!(status, 422, "{body}");
}

/// A 3D Filament Profiles export: Basic Red on Rack A, tagged, and used up; Acme Moss on a new
/// shelf and as a refill in an AMS, the two disagreeing on TD; an Acme white the catalog lacks;
/// and a Prusament PETG color the catalog lacks, of a filament it has.
const FILE: &str = r##"[
    {"short_code": "n1", "brand": "Bambu Lab", "material": "PLA", "material_type": "Basic",
     "color": "Red (10200)", "rgb": "#C12E1F", "remaining_grams": 800, "location": "Shelf: Rack A",
     "spool_preferred_nozzle_temp": 250, "other_tag_ids": "04:aa:bb:cc", "notes": "Dry first",
     "spool_last_dried_date": "2026-01-02", "batch_code": "B7"},
    {"short_code": "c1", "brand": "Acme", "material": "PLA", "material_type": "Matte",
     "color": "Moss", "rgb": "#4A5D23", "spool_td_value": 1.5, "location": "Shelf: Garage",
     "spool_purchase_price": 20, "spool_purchase_link": "https://www.shop.example/moss"},
    {"short_code": "r1", "brand": "Acme", "material": "PLA", "material_type": "Matte",
     "color": "Moss", "rgb": "#4A5D23", "spool_td_value": 2, "spool_spool_type": "Refill",
     "spool_empty_spool_weight": 240, "location": "Shelf: H3C AMS 1"},
    {"short_code": "u1", "brand": "Bambu Lab", "material": "PLA", "material_type": "Basic",
     "color": "Red (10200)", "location": "Empty", "remaining_grams": 0,
     "spool_purchase_price": 18, "spool_purchase_currency": "usd", "other_tag_ids": "04:dd"},
    {"short_code": "w1", "brand": "Acme", "material": "PLA", "material_type": "Silk",
     "color": "White", "rgb": "#FAFAFA"},
    {"short_code": "p1", "brand": "Prusament", "material": "PETG", "material_type": "PETG",
     "color": "Galaxy Black", "rgb": "#111111"}
]"##;

async fn rack_a(service: &Service) -> String {
    let (status, rack) = service
        .post(
            "/api/filament/places",
            json!({ "name": "Rack A", "kind": "shelf" }),
        )
        .await;
    assert_eq!(status, 201, "{rack}");
    let code = rack["code"].as_str().unwrap_or_default();
    assert_eq!(code.len(), 3, "{rack}");
    code.to_string()
}

/// Rack A, and the printer H3C with its AMS. Answers the codes of Rack A and the AMS.
async fn workshop(service: &Service) -> (String, String) {
    let rack = rack_a(service).await;
    let printer = Uuid::from_u128(1);
    sqlx::query("insert into printers (id, name, model) values ($1, 'H3C', 'H3C')")
        .bind(printer)
        .execute(&service.machines_pool)
        .await
        .expect("Machines printer");
    crate::owner_sql!(
        &service.pool,
        sqlx::query(
            "insert into places (id, code, kind, name, printer_id, unit_id, position_count) \
             values ($1, 'HAM', 'ams', 'H3C A', $2, 0, 4)",
        )
        .bind(Uuid::from_u128(10))
        .bind(printer),
        execute
    )
    .expect("Filament place");
    // Reading the places adds the printer's External holder now, before a test counts what is
    // stored, rather than whenever the service's background watch gets to it.
    service.get("/api/filament/places").await;
    (rack, "HAM".to_string())
}

async fn preview(service: &Service, file: &str) -> Value {
    let (status, preview) = service
        .post(
            PREVIEW,
            json!({ "source": "filament_profiles", "file": file }),
        )
        .await;
    assert_eq!(status, 200, "{preview}");
    preview
}

/// The key of the preview's filament whose spools include `source_id`.
fn key(preview: &Value, source_id: &str) -> String {
    preview["filaments"]
        .as_array()
        .expect("filaments")
        .iter()
        .find(|filament| {
            filament["source_ids"]
                .as_array()
                .expect("ids")
                .contains(&json!(source_id))
        })
        .and_then(|filament| filament["key"].as_str())
        .expect("key")
        .to_string()
}

/// The import of `file` with `choices`.
async fn import(service: &Service, file: &str, choices: Value) -> (u16, Value) {
    let mut body = json!({ "source": "filament_profiles", "file": file });
    body.as_object_mut()
        .expect("body")
        .extend(choices.as_object().expect("choices").clone());
    service.post(IMPORT, body).await
}

#[derive(serde::Serialize, sqlx::FromRow)]
struct StoredSpool {
    #[serde(skip)]
    id: Uuid,
    code: String,
    link: Option<Uuid>,
    place: Option<String>,
    home: Option<String>,
    starting: f64,
    remaining: f64,
    bought_as: String,
    holder: Option<String>,
    own_spool: Option<f64>,
    price: Option<f64>,
    currency: Option<String>,
    seller: Option<String>,
    notes: Option<String>,
    archived: bool,
    details: Option<Value>,
    details_edited: Value,
    source_id: Option<String>,
    #[sqlx(skip)]
    tags: Option<Vec<String>>,
}

/// Every spool, as the import stored it, in the order it was added.
async fn spools(service: &Service) -> Vec<Value> {
    let spools: Vec<StoredSpool> = crate::owner_sql!(
        &service.pool,
        sqlx::query_as(
            "select s.id, s.code, s.catalog_id as link, p.name as place, h.name as home, \
             cast(s.starting_weight_grams as double precision) as starting, \
             cast(s.remaining_weight_grams as double precision) as remaining, \
             s.bought_as, r.name as holder, \
             cast(s.own_spool_weight_grams as double precision) as own_spool, \
             cast(s.price as double precision) as price, s.currency, s.seller, s.notes, \
             s.archived_at is not null as archived, s.details, s.details_edited, \
             (select i.source_id from spool_imports i where i.spool_id = s.id) as source_id \
             from spools s left join places p on p.id = s.place_id \
             left join places h on h.id = s.home_place_id \
             left join reusable_spool_types r on r.id = s.reusable_spool_type_id \
             order by s.number",
        ),
        fetch_all
    )
    .expect("spools");
    let tags: Vec<(Uuid, String)> = crate::owner_sql!(
        &service.pool,
        sqlx::query_as("select spool_id, value from spool_tags order by value"),
        fetch_all
    )
    .expect("tags");
    let mut tags_by_spool = HashMap::<Uuid, Vec<String>>::new();
    for (spool, tag) in tags {
        tags_by_spool.entry(spool).or_default().push(tag);
    }
    spools
        .into_iter()
        .map(|mut spool| {
            spool.tags = tags_by_spool.remove(&spool.id);
            json!(spool)
        })
        .collect()
}

/// How many rows the tables an import writes hold.
async fn stored(service: &Service) -> (i64, i64, i64, i64, i64, i64) {
    crate::owner_sql!(
        &service.pool,
        sqlx::query_as(
            "select (select count(*) from spools), (select count(*) from places), \
             (select count(*) from spool_imports), (select count(*) from reusable_spool_types), \
             (select count(*) from spool_tags), (select count(*) from spool_events)",
        ),
        fetch_one
    )
    .expect("counts")
}

#[tokio::test]
async fn an_import_stores_every_spool_as_chosen() {
    let service = service().await;
    let (rack, _) = workshop(&service).await;
    let shown = preview(&service, FILE).await;
    assert_eq!(shown["filaments"][3]["match"]["kind"], "filament_only");
    let choices = json!({
        "currency": "eur",
        "filaments": { key(&shown, "w1"): { "color_id": JADE_WHITE } },
        "differences": { key(&shown, "c1"): { "td": 2.0 } },
        "refills": [{ "empty_grams": 240, "name": "Acme reusable" }],
        "places": { "Garage": { "create": true } },
        "on_printer": { "place": rack },
    });

    let (status, added) = import(&service, FILE, choices).await;
    assert_eq!(status, 201, "{added}");
    let spools = spools(&service).await;
    let codes: Vec<&Value> = spools.iter().map(|spool| &spool["code"]).collect();
    assert_eq!(
        added,
        json!({ "spools": 6, "codes": codes, "places_created": 1,
                "reusable_spools_created": 1, "skipped": 0 })
    );
    let ids: Vec<&Value> = spools.iter().map(|spool| &spool["source_id"]).collect();
    assert_eq!(ids, ["n1", "c1", "r1", "u1", "w1", "p1"]);
    linked_as_chosen(&service, &spools).await;
    custom_as_chosen(&spools);
}

/// Basic Red, used up and not, and the Acme white linked to Jade White.
async fn linked_as_chosen(service: &Service, spools: &[Value]) {
    let red = &spools[0];
    assert_eq!(red["link"], BASIC_RED);
    assert_eq!(
        (&red["place"], &red["home"]),
        (&json!("Rack A"), &json!("Rack A"))
    );
    assert_eq!(
        (&red["starting"], &red["remaining"]),
        (&json!(1000.0), &json!(800.0))
    );
    assert_eq!(
        red["details_edited"],
        json!({ "filament.nozzle": { "min": 250.0, "max": 250.0 } }),
        "the file's values that differ from the catalog's are the spool's own"
    );
    assert_eq!(red["tags"], json!(["04:aa:bb:cc"]));
    assert_eq!(
        red["notes"],
        "Dry first\nLast dried: 2026-01-02\nBatch code: B7"
    );
    let history = service
        .get(&format!("/api/filament/spools/{}", service.code(1).await))
        .await;
    assert_eq!(kinds(&history), ["added"]);

    let used_up = &spools[3];
    assert_eq!(used_up["archived"], true);
    assert_eq!(
        (&used_up["remaining"], &used_up["place"]),
        (&json!(0.0), &Value::Null)
    );
    assert_eq!(
        (&used_up["price"], &used_up["currency"]),
        (&json!(18.0), &json!("USD"))
    );
    assert_eq!(used_up["tags"], Value::Null, "a used-up spool takes no tag");
    let history = service
        .get(&format!("/api/filament/spools/{}", service.code(4).await))
        .await;
    assert_eq!(kinds(&history), ["added", "used_up"]);

    let white = &spools[4];
    assert_eq!(white["link"], JADE_WHITE);
    assert_eq!(white["details_edited"], json!({ "color.hex": "#FAFAFA" }));
    assert_eq!(white["place"], Value::Null, "no location: not placed");
}

/// Acme Moss on a new shelf and as a refill, and the Prusament PETG.
fn custom_as_chosen(spools: &[Value]) {
    let moss = &spools[1];
    assert_eq!(moss["link"], Value::Null, "a custom spool");
    assert_eq!(moss["details"]["brand"], "Acme");
    assert_eq!(moss["details"]["filament"]["name"], "PLA Matte");
    assert_eq!(moss["details"]["color"]["name"], "Moss");
    assert_eq!(moss["details"]["color"]["hex"], "#4A5D23");
    assert_eq!(
        (&moss["place"], &moss["home"]),
        (&json!("Garage"), &json!("Garage"))
    );
    assert_eq!(
        (&moss["price"], &moss["currency"]),
        (&json!(20.0), &json!("EUR"))
    );
    assert_eq!(moss["seller"], "shop.example");
    assert_eq!(
        moss["notes"],
        "Purchase link: https://www.shop.example/moss"
    );

    let refill = &spools[2];
    assert_eq!(refill["bought_as"], "refill");
    assert_eq!(refill["holder"], "Acme reusable");
    assert_eq!(
        refill["place"], "Rack A",
        "the printer's spools go where chosen"
    );
    for spool in [moss, refill] {
        assert_eq!(
            spool["details"]["color"]["transmission_distance"], 2.0,
            "the value chosen is on every spool of the filament"
        );
    }

    let petg = &spools[5];
    assert_eq!(petg["link"], Value::Null);
    assert_eq!(petg["details"]["brand"], "Prusament");
    assert_eq!(petg["details"]["color"]["name"], "Galaxy Black");
    assert_eq!(
        petg["details"]["filament"]["nozzle"],
        json!({ "min": 230.0, "max": 250.0 }),
        "a custom spool of a catalog filament starts from it"
    );
}

/// Basic Red on a shelf the file names, then a second Basic Red with more left than a spool can
/// hold.
const TOO_LARGE: &str = r##"[
    {"short_code": "a1", "brand": "Bambu Lab", "material": "PLA", "material_type": "Basic", "color": "Red (10200)",
     "location": "Shelf: Attic"},
    {"short_code": "a2", "brand": "Bambu Lab", "material": "PLA", "material_type": "Basic", "color": "Red (10200)",
     "remaining_grams": 10000000000}
]"##;

#[tokio::test]
async fn an_import_that_fails_part_way_stores_nothing() {
    let service = service().await;
    workshop(&service).await;
    let before = stored(&service).await;
    let choices = json!({ "places": { "Attic": { "create": true, "name": "Attic shelf" } } });

    let (status, body) = import(&service, TOO_LARGE, choices).await;
    assert_eq!(status, 422, "{body}");
    assert_eq!(body["error"], "A weight or price is too large.");
    assert_eq!(
        stored(&service).await,
        before,
        "not the shelf, nor the first spool"
    );
}

#[tokio::test]
async fn a_choice_sent_as_false_is_refused_and_stores_nothing() {
    let service = service().await;
    workshop(&service).await;
    let shown = preview(&service, FILE).await;
    let before = stored(&service).await;
    let red = key(&shown, "n1");
    for choices in [
        json!({ "currency": "EUR", "places": { "Garage": { "create": false } } }),
        json!({ "currency": "EUR", "filaments": { red: { "custom": false } } }),
        json!({ "currency": "EUR", "on_printer": { "not_placed": false } }),
    ] {
        let (status, body) = import(&service, FILE, choices.clone()).await;
        assert_eq!(status, 422, "{choices}: {body}");
    }
    assert_eq!(stored(&service).await, before, "no shelf, no spool");
}

#[tokio::test]
async fn a_choice_that_does_not_fit_the_preview_is_refused_and_stores_nothing() {
    let service = service().await;
    let (_, ams) = workshop(&service).await;
    let shown = preview(&service, FILE).await;
    let before = stored(&service).await;
    let moss = key(&shown, "c1");
    let same_hex = format!("The spools of {moss} do not differ on hex.");
    let refused = [
        (
            json!({}),
            "Choose the currency of the prices the file gives without one.",
        ),
        (
            json!({ "currency": "EURO" }),
            "The currency must be a three-letter code, such as USD.",
        ),
        (
            json!({ "currency": "EUR", "filaments": { "name:nothing": { "custom": true } } }),
            "The file has no filament name:nothing.",
        ),
        (
            json!({ "currency": "EUR", "filaments": { moss.clone(): { "color_id": "nope" } } }),
            "The catalog has no color nope.",
        ),
        (
            json!({ "currency": "EUR", "differences": { moss.clone(): { "td": 3 } } }),
            "That td is not one of the choices.",
        ),
        (
            json!({ "currency": "EUR", "differences": { moss.clone(): { "hex": "#000000" } } }),
            same_hex.as_str(),
        ),
        (
            json!({ "currency": "EUR", "differences": { "name:nothing": {} } }),
            "The spools of name:nothing do not differ.",
        ),
        (
            json!({ "currency": "EUR", "places": { "Cellar": { "not_placed": true } } }),
            "The file names no place Cellar.",
        ),
        (
            json!({ "currency": "EUR", "places": { "Garage": { "place": ams } } }),
            "Spools go on one of your shelves, cabinets or dryers, not into a printer.",
        ),
        (
            json!({ "currency": "EUR", "on_printer": { "place": ams } }),
            "Spools go on one of your shelves, cabinets or dryers, not into a printer.",
        ),
        (
            json!({ "currency": "EUR", "refills": [{ "empty_grams": 99, "name": "X" }] }),
            "No refill in the file weighs 99 g empty.",
        ),
        (
            json!({ "currency": "EUR", "refills": [{ "empty_grams": 240,
                 "reusable_spool_id": "00000000-0000-0000-0000-000000000000" }] }),
            "That reusable spool type does not weigh 240 g empty.",
        ),
        (
            json!({ "currency": "EUR", "refills": [{ "empty_grams": 240, "name": " " }] }),
            "Give the reusable spool a name.",
        ),
        (
            json!({ "currency": "EUR", "skip": ["n1"] }),
            "Spool n1 is not a likely duplicate, so it is not left out.",
        ),
    ];
    for (choices, words) in refused {
        let (status, body) = import(&service, FILE, choices.clone()).await;
        assert_eq!(
            (status, body["error"].as_str()),
            (422, Some(words)),
            "{choices}"
        );
    }
    assert_eq!(stored(&service).await, before);
}

/// A spool in an AMS and a used-up one, as Spoolman exports them.
const SPOOLMAN: &str = "id,used_weight,initial_weight,location,price,archived,filament.id,\
filament.name,filament.material,filament.vendor.name,filament.color_hex\n\
1,100,1000,AMS 1,25,false,7,PLA,Matte,Acme,4A5D23\n\
2,1000,1000,,,true,7,PLA,Matte,Acme,4A5D23\n";

#[tokio::test]
async fn importing_the_same_file_again_skips_what_it_added() {
    let service = service().await;
    let choices = json!({ "currency": "USD", "used_up": false });
    let body = |file: &str| json!({ "source": "spoolman", "file": file });
    let mut first = body(SPOOLMAN);
    first
        .as_object_mut()
        .expect("body")
        .extend(choices.as_object().expect("choices").clone());

    let (status, added) = service.post(IMPORT, first.clone()).await;
    assert_eq!(status, 201, "{added}");
    assert_eq!(
        added["codes"],
        json!([service.code(1).await]),
        "the used-up spool is left out when asked"
    );
    assert_eq!(added["skipped"], 1);
    let spools = spools(&service).await;
    assert_eq!(
        spools[0]["place"],
        Value::Null,
        "printer spools default to Holding"
    );
    assert_eq!(
        (&spools[0]["remaining"], &spools[0]["price"]),
        (&json!(900.0), &json!(25.0))
    );

    let (status, again) = service.post(IMPORT, first).await;
    assert_eq!(status, 201, "{again}");
    assert_eq!(
        again,
        json!({ "spools": 0, "codes": [], "places_created": 0,
                "reusable_spools_created": 0, "skipped": 2 })
    );
}

#[tokio::test]
async fn an_unticked_likely_duplicate_is_left_out() {
    let service = service().await;
    let code = service
        .add(json!({ "color_id": BASIC_RED, "starting_weight_grams": 1000, "bought_as": "spool" }))
        .await;
    let file = r##"[
        {"short_code": "d1", "brand": "Bambu Lab", "material": "PLA", "material_type": "Basic",
         "color": "Red (10200)", "remaining_grams": 1000},
        {"short_code": "d2", "brand": "Bambu Lab", "material": "PLA", "material_type": "Basic",
         "color": "Red (10200)", "remaining_grams": 1000}
    ]"##;
    let shown = preview(&service, file).await;
    assert_eq!(
        shown["likely_duplicates"][0]["yours"][0]["code"],
        json!(code)
    );

    let (status, added) = import(&service, file, json!({ "skip": ["d1"] })).await;
    assert_eq!(status, 201, "{added}");
    assert_eq!(
        (&added["codes"], &added["skipped"]),
        (&json!([service.code(2).await]), &json!(1))
    );
    assert_eq!(spools(&service).await[1]["source_id"], "d2");
}

#[tokio::test]
async fn a_file_that_gives_two_spools_one_id_is_refused_and_stores_nothing() {
    let service = service().await;
    let before = stored(&service).await;
    let file = file_of(&[
        moss("a1", json!({ "location": "Shelf: Attic" })),
        json!({ "short_code": "a1", "brand": "Acme", "material": "PLA", "material_type": "Silk",
                "color": "White" }),
    ]);

    let (status, body) = import(&service, &file, json!({})).await;
    assert_eq!(status, 422, "{body}");
    assert_eq!(
        body["error"],
        "Spool 1 and Spool 2 have the same id, a1. Each spool in the file needs its own."
    );
    assert_eq!(stored(&service).await, before);
}

#[tokio::test]
async fn a_file_the_reader_cannot_read_is_refused() {
    let service = service().await;
    let (status, body) = service
        .post(IMPORT, json!({ "source": "spoolman", "file": FILE }))
        .await;
    assert_eq!(status, 422, "{body}");
    let refusal = read(Source::Spoolman, FILE.as_bytes()).expect_err("the reader refuses the file");
    assert_eq!(body["error"], refusal.message());
}

/// Three spools of one Spoolman filament, two of them agreeing on every value the third differs
/// on.
const DIFFERING: &str = "id,used_weight,initial_weight,spool_weight,filament.id,filament.name,\
filament.material,filament.vendor.name,filament.color_hex,filament.diameter,filament.density,\
filament.settings_extruder_temp,filament.settings_bed_temp\n\
1,0,1000,200,7,PLA,Matte,Acme,4A5D23,1.75,1.24,210,60\n\
2,0,1000,200,7,PLA,Matte,Acme,4A5D23,1.75,1.24,210,60\n\
3,0,750,150,7,Matte,PETG,Acme,112233,2.85,1.3,230,70\n";

#[tokio::test]
async fn the_values_that_differ_are_the_ones_chosen_or_preselected_on_every_spool() {
    let service = service().await;
    let body = json!({
        "source": "spoolman",
        "file": DIFFERING,
        "differences": { "file:7": { "material": "PETG" } },
    });
    let (status, added) = service.post(IMPORT, body).await;
    assert_eq!(status, 201, "{added}");

    for spool in spools(&service).await {
        let details = &spool["details"];
        let shown = (
            &details["filament"]["material"],
            &details["color"]["hex"],
            &details["size"]["diameter"],
            &details["filament"]["density"],
            &details["filament"]["nozzle"],
            &details["filament"]["bed"],
        );
        let expected = (
            &json!("PETG"),
            &json!("#4A5D23"),
            &json!(1.75),
            &json!(1.24),
            &json!({ "min": 210.0, "max": 210.0 }),
            &json!({ "min": 60.0, "max": 60.0 }),
        );
        assert_eq!(shown, expected, "{spool}");
        assert_eq!(
            (&spool["starting"], &spool["own_spool"]),
            (&json!(1000.0), &json!(200.0))
        );
    }
}

/// Basic Red on Rack A, refills with and without an empty weight, and a spool in an AMS.
const CHOSEN: &str = r##"[
    {"short_code": "m1", "brand": "Bambu Lab", "material": "PLA", "material_type": "Basic",
     "color": "Red (10200)", "location": "Shelf: Rack A", "remaining_grams": 500},
    {"short_code": "r2", "brand": "Acme", "material": "PLA", "material_type": "Matte",
     "color": "Moss", "spool_spool_type": "Refill", "spool_empty_spool_weight": 240},
    {"short_code": "r3", "brand": "Acme", "material": "PLA", "material_type": "Matte",
     "color": "Moss", "spool_spool_type": "Refill", "location": "Shelf: AMS"}
]"##;

#[tokio::test]
async fn unmapped_locations_default_to_holding_not_the_busiest_shelf() {
    let service = service().await;
    let (rack, _) = workshop(&service).await;
    check_import_locations(&service, &rack, "on_printer").await;
}

#[tokio::test]
async fn standalone_previews_and_imports_locations_without_a_printer_list() {
    let service = support::standalone().await;
    let rack = rack_a(&service).await;
    check_import_locations(&service, &rack, "new").await;
}

async fn check_import_locations(service: &Service, rack: &str, h3c_kind: &str) {
    service
        .add(json!({
            "color_id": JADE_WHITE, "starting_weight_grams": 250, "bought_as": "spool",
            "place": rack
        }))
        .await;
    let file = file_of(&[
        moss("a", json!({ "location": "Shelf: Rack A" })),
        moss("b", json!({ "location": "Shelf: Rack" })),
        moss("c", json!({ "location": "Shelf: Garage" })),
        moss("d", json!({ "location": "Shelf: AMS 1" })),
        moss("h", json!({ "location": "Shelf: H3C" })),
        moss("e", json!({})),
    ]);
    let shown = preview(service, &file).await;
    let locations = &shown["places"]["locations"];
    assert_eq!(locations[0]["place"]["code"], rack);
    assert_eq!(locations[3]["kind"], "on_printer", "AMS in the file");
    assert_eq!(locations[4]["text"], "H3C");
    assert_eq!(locations[4]["kind"], h3c_kind);

    let (status, answer) = import(service, &file, json!({})).await;
    assert_eq!(status, 201, "{answer}");
    assert_eq!(answer["places_created"], 0);
    let spools = spools(service).await;
    assert_eq!(spools[1]["place"], "Rack A");
    let held: Vec<&Value> = spools[2..].iter().map(|spool| &spool["place"]).collect();
    assert_eq!(held, [&Value::Null; 5]);
}

#[tokio::test]
async fn a_person_can_keep_a_match_custom_and_leave_spools_not_placed() {
    let service = service().await;
    let (rack, _) = workshop(&service).await;
    service
        .add(
            json!({ "color_id": JADE_WHITE, "starting_weight_grams": 250, "bought_as": "spool",
                     "place": rack }),
        )
        .await;
    let (status, reusable) = service
        .post(
            "/api/filament/reusable-spools",
            json!({ "name": "Bambu reusable", "empty_weight_grams": 240 }),
        )
        .await;
    assert_eq!(status, 201, "{reusable}");
    let shown = preview(&service, CHOSEN).await;
    assert_eq!(shown["places"]["printer_destination"], Value::Null);
    let red = key(&shown, "m1");

    let new_without_weight = json!({ "refills": [{ "empty_grams": null, "name": "Loose" }] });
    let (status, body) = import(&service, CHOSEN, new_without_weight).await;
    assert_eq!(status, 422, "{body}");
    assert_eq!(
        body["error"],
        "Refills without an empty spool weight go on a reusable spool type you have."
    );

    let choices = json!({
        "filaments": { red: { "custom": true } },
        "places": { "Rack A": { "not_placed": true } },
        "on_printer": { "not_placed": true },
    });
    let (status, added) = import(&service, CHOSEN, choices).await;
    assert_eq!(status, 201, "{added}");
    let spools = spools(&service).await;
    let red = &spools[1];
    assert_eq!(red["link"], Value::Null, "kept as a custom spool");
    assert_eq!(red["details"]["brand"], "Bambu Lab");
    assert_eq!(red["details"]["color"]["name"], "Red");
    assert_eq!(
        (&red["starting"], &red["remaining"]),
        (&json!(1000.0), &json!(500.0))
    );
    let placed: Vec<&Value> = spools[1..].iter().map(|spool| &spool["place"]).collect();
    assert_eq!(placed, [&Value::Null; 3]);
    assert_eq!(
        spools[2]["holder"], "Bambu reusable",
        "your type of that weight"
    );
    assert_eq!(
        spools[3]["holder"],
        Value::Null,
        "a refill without a weight goes on none"
    );
}

/// A 3D Filament Profiles file of `rows`, each a spool's JSON object.
fn file_of(rows: &[Value]) -> String {
    Value::Array(rows.to_vec()).to_string()
}

/// An Acme Moss spool `id` with `values` of its own.
fn moss(id: &str, values: Value) -> Value {
    let mut spool = json!({ "short_code": id, "brand": "Acme", "material": "PLA",
                            "material_type": "Matte", "color": "Moss" });
    spool
        .as_object_mut()
        .expect("spool")
        .extend(values.as_object().expect("values").clone());
    spool
}

#[tokio::test]
async fn a_tag_another_spool_takes_meanwhile_is_a_conflict_and_stores_nothing() {
    let service = service().await;
    service
        .add(json!({ "color_id": BASIC_RED, "starting_weight_grams": 1000, "bought_as": "spool" }))
        .await;
    claim_tag_on_spool_insert(&service.pool).await;
    let before = stored(&service).await;
    let file = file_of(&[moss("t1", json!({ "other_tag_ids": "04:AA" }))]);

    let (status, body) = import(&service, &file, json!({})).await;
    assert_eq!(status, 409, "{body}");
    assert_eq!(body["error"], "That NFC tag is already on another spool.");
    assert_eq!(stored(&service).await, before);
}

/// Claim the tag for spool 1 after the import has checked existing tags.
async fn claim_tag_on_spool_insert(database: &Database) {
    // Reuse spool 1's UUID as the new tag's ID: the keys belong to different tables.
    match database {
        Database::Postgres(pool) => {
            sqlx::raw_sql(
                "create function claim() returns trigger language plpgsql as $$ begin
                     insert into spool_tags (id, spool_id, kind, value)
                     select id, id, 'nfc', '04:AA' from spools where number = 1 on conflict do nothing;
                     return new;
                 end $$;
                 create trigger claim after insert on spools for each row execute function claim()",
            )
            .execute(pool)
            .await
            .expect("install late NFC claim");
        }
        Database::Sqlite(pool) => {
            sqlx::query(
                "create trigger claim after insert on spools begin
                     insert into spool_tags (id, spool_id, kind, value)
                     select id, id, 'nfc', '04:AA' from spools where number = 1 on conflict do nothing;
                 end",
            )
            .execute(pool)
            .await
            .expect("install late NFC claim");
        }
    }
}

#[tokio::test]
async fn an_import_refuses_an_occupied_postgres_advisory_lock_and_stores_nothing() {
    let service = service().await;
    let Database::Postgres(pool) = &service.pool else {
        eprintln!("Import contention probe needs PostgreSQL's import advisory lock");
        return;
    };
    let before = stored(&service).await;
    // Another import holds the lock every import takes until it finishes.
    let mut running = pool.begin().await.expect("begin");
    sqlx::query("select pg_advisory_xact_lock(x'494d504f5254'::bigint)")
        .execute(&mut *running)
        .await
        .expect("lock");
    let file = file_of(&[moss("m1", json!({}))]);

    // Bounded, so an import that waits for the lock fails rather than hanging.
    let waited = Duration::from_secs(30);
    let (status, body) = tokio::time::timeout(waited, import(&service, &file, json!({})))
        .await
        .expect("answered without waiting for the other import");
    assert_eq!(status, 409, "{body}");
    assert_eq!(
        body["error"],
        "Another import is running. Try again when it finishes."
    );
    assert_eq!(stored(&service).await, before);

    running.rollback().await.expect("finish");
    let (status, body) = import(&service, &file, json!({})).await;
    assert_eq!(status, 201, "{body}");
}

#[tokio::test]
async fn one_tag_written_two_ways_in_a_file_goes_on_the_first_spool_only() {
    let service = service().await;
    let file = file_of(&[
        moss("t1", json!({ "other_tag_ids": "04:BB" })),
        moss("t2", json!({ "other_tag_ids": "04bb" })),
    ]);

    let (status, added) = import(&service, &file, json!({})).await;
    assert_eq!(status, 201, "{added}");
    let spools = spools(&service).await;
    assert_eq!(spools[0]["tags"], json!(["04:BB"]));
    assert_eq!(
        spools[1]["tags"].as_array().map_or(0, Vec::len),
        0,
        "{}",
        spools[1]
    );
}

/// More NFC tags than Postgres can lock individually in one transaction by default.
#[tokio::test]
async fn an_import_stores_thousands_of_new_tags_in_one_transaction() {
    let service = service().await;
    let tags: Vec<String> = (0..25_000).map(|n| format!("{n:08X}")).collect();
    let file = file_of(&[moss("t1", json!({ "other_tag_ids": tags.join(",") }))]);

    let (status, added) = import(&service, &file, json!({})).await;
    assert_eq!(status, 201, "{added}");
    let linked: i64 = crate::owner_sql!(
        &service.pool,
        sqlx::query_scalar("select count(*) from spool_tags where kind = 'nfc'"),
        fetch_one
    )
    .expect("count");
    assert_eq!(linked, 25_000);
}

#[tokio::test]
async fn an_rfid_tag_with_the_same_id_does_not_make_a_spool_already_here() {
    let service = service().await;
    service
        .add(json!({ "color_id": BASIC_RED, "starting_weight_grams": 1000, "bought_as": "spool" }))
        .await;
    crate::owner_sql!(
        &service.pool,
        sqlx::query(
            "insert into spool_tags (id, spool_id, kind, value) \
             select $1, id, 'bambu_rfid', '04AA' from spools where number = 1",
        )
        .bind(Uuid::new_v4()),
        execute
    )
    .expect("rfid tag");
    let file = file_of(&[moss("t1", json!({ "other_tag_ids": "04:AA" }))]);

    let (status, added) = import(&service, &file, json!({})).await;
    assert_eq!(status, 201, "{added}");
    assert_eq!(added["codes"], json!([service.code(2).await]), "{added}");
    assert_eq!(spools(&service).await[1]["tags"], json!(["04:AA"]));
}

#[tokio::test]
async fn a_refill_keeps_the_holder_of_the_weight_the_file_gives_it() {
    let service = service().await;
    let file = file_of(&[
        moss(
            "r1",
            json!({ "spool_spool_type": "Refill", "spool_empty_spool_weight": 240 }),
        ),
        moss(
            "r2",
            json!({ "spool_spool_type": "Refill", "spool_empty_spool_weight": 300 }),
        ),
    ]);
    let shown = preview(&service, &file).await;
    let choices = json!({
        "differences": { key(&shown, "r1"): { "empty_spool_weight_grams": 300 } },
        "refills": [{ "empty_grams": 240, "name": "Light" }, { "empty_grams": 300, "name": "Heavy" }],
    });

    let (status, added) = import(&service, &file, choices).await;
    assert_eq!(status, 201, "{added}");
    let holders: Vec<Value> = spools(&service)
        .await
        .iter()
        .map(|s| s["holder"].clone())
        .collect();
    assert_eq!(holders, [json!("Light"), json!("Heavy")]);
}

#[tokio::test]
async fn only_the_shelves_and_reusable_spools_a_spool_added_uses_are_added() {
    let service = service().await;
    let file = file_of(&[
        moss(
            "gone",
            json!({ "spool_spool_type": "Refill", "spool_empty_spool_weight": 300,
                             "location": "Shelf: Garage", "remaining_grams": 0 }),
        ),
        moss(
            "kept",
            json!({ "spool_spool_type": "Refill", "spool_empty_spool_weight": 400,
                             "location": "Shelf: Attic" }),
        ),
    ]);
    let choices = json!({
        "used_up": false,
        "places": { "Garage": { "create": true }, "Attic": { "create": true } },
    });

    let (status, added) = import(&service, &file, choices).await;
    assert_eq!(status, 201, "{added}");
    assert_eq!(
        (&added["places_created"], &added["reusable_spools_created"]),
        (&json!(1), &json!(1))
    );
    let kept = &spools(&service).await[0];
    assert_eq!(
        (&kept["place"], &kept["holder"]),
        (&json!("Attic"), &json!("Reusable spool 400 g"))
    );
    let names: Vec<String> = crate::owner_sql!(
        &service.pool,
        sqlx::query_scalar("select name from places"),
        fetch_all
    )
    .expect("places");
    assert_eq!(names, ["Attic"]);
}

#[tokio::test]
async fn refills_without_a_weight_go_on_any_of_your_reusable_spools() {
    let service = service().await;
    let (status, reusable) = service
        .post(
            "/api/filament/reusable-spools",
            json!({ "name": "Bambu reusable", "empty_weight_grams": 240 }),
        )
        .await;
    assert_eq!(status, 201, "{reusable}");
    let file = file_of(&[moss("r1", json!({ "spool_spool_type": "Refill" }))]);
    let choices =
        json!({ "refills": [{ "empty_grams": null, "reusable_spool_id": reusable["id"] }] });

    let (status, added) = import(&service, &file, choices).await;
    assert_eq!(status, 201, "{added}");
    assert_eq!(spools(&service).await[0]["holder"], "Bambu reusable");
}

#[tokio::test]
async fn a_new_reusable_spool_of_a_weight_below_nothing_is_refused() {
    let service = service().await;
    let file = file_of(&[moss(
        "r1",
        json!({ "spool_spool_type": "Refill", "spool_empty_spool_weight": -1 }),
    )]);
    let before = stored(&service).await;

    let (status, body) = import(&service, &file, json!({})).await;
    assert_eq!(status, 422, "{body}");
    assert_eq!(body["error"], "The empty weight cannot be below 0 g.");
    assert_eq!(stored(&service).await, before);
}

#[tokio::test]
async fn one_hex_on_a_multi_color_catalog_color_is_the_spools_color() {
    let service = service().await;
    let file = file_of(&[
        json!({ "short_code": "b1", "brand": "Bambu Lab", "material": "PLA",
        "material_type": "Silk+", "color": "Blue Purple", "rgb": "#2850E0" }),
    ]);
    let shown = preview(&service, &file).await;
    let blue_purple = "0f6c2f6e-0001-4000-8000-000000000004";
    let choices = json!({ "filaments": { key(&shown, "b1"): { "color_id": blue_purple } } });

    let (status, added) = import(&service, &file, choices).await;
    assert_eq!(status, 201, "{added}");
    let spool = &spools(&service).await[0];
    assert_eq!(spool["details_edited"], json!({ "color.hexes": [] }));
}
