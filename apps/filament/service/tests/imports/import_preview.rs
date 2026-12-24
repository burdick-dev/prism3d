//! The import preview (#123, step 8) compares a file with the
//! places, printers, tags, spools and reusable spools you have, and stores nothing. The files
//! are small and invented.

use crate::support;

use filament::import::Source;
use filament::import::read;
use serde_json::Value;
use serde_json::json;
use support::BASIC_RED;
use support::Service;
use support::kinds;
use support::service;

const PREVIEW: &str = "/api/filament/import/preview";

/// A 3D Filament Profiles JSON export: the spools already here, a spool like ones you added by
/// hand, a refill on a printer, and spools on a shelf of yours and on a new one.
const FILE: &str = r##"[
    {"short_code": "old1", "brand": "Bambu Lab", "material": "PLA", "material_type": "Basic", "color": "Red (10200)"},
    {"short_code": "t1", "brand": "Bambu Lab", "material": "PLA", "material_type": "Basic", "color": "Red (10200)", "other_tag_ids": "04:a1:b2:c3"},
    {"short_code": "n1", "brand": "Bambu Lab", "material": "PLA", "material_type": "Basic", "color": "Red (10200)", "remaining_grams": 1000, "location": "Shelf: rack a"},
    {"short_code": "r1", "brand": "Acme", "material": "PLA", "material_type": "Matte", "color": "Moss", "spool_spool_type": "Refill", "spool_empty_spool_weight": 240, "location": "Shelf: H3C AMS 1"},
    {"short_code": "g1", "brand": "Acme", "material": "PLA", "material_type": "Matte", "color": "Moss", "location": "Shelf: Garage", "spool_purchase_price": 20, "spool_purchase_currency": "usd"}
]"##;

async fn red_spool(service: &Service, place: Option<&str>) -> String {
    service
        .add(json!({
            "color_id": BASIC_RED,
            "starting_weight_grams": 1000,
            "bought_as": "spool",
            "place": place,
        }))
        .await
}

async fn imported(service: &Service, source: &str, source_id: &str, code: &str) {
    crate::owner_sql!(
        &service.pool,
        sqlx::query(
            "insert into spool_imports (source, source_id, spool_id) \
             select $1, $2, id from spools where code = $3",
        )
        .bind(source)
        .bind(source_id)
        .bind(code),
        execute
    )
    .expect("import record");
}

/// How many rows the tables an import would write hold.
async fn stored(service: &Service) -> (i64, i64, i64, i64, i64) {
    crate::owner_sql!(
        &service.pool,
        sqlx::query_as(
            "select (select count(*) from spools), (select count(*) from places), \
             (select count(*) from spool_imports), (select count(*) from reusable_spool_types), \
             (select count(*) from spool_tags)",
        ),
        fetch_one
    )
    .expect("counts")
}

/// Rack A holding the first two spools, the second tagged, the third imported before, the fourth
/// imported from Spoolman as "g1", the printer H3C, and a 240 g reusable spool. Answers Rack A's
/// id.
async fn workshop(service: &Service) -> String {
    let (status, rack) = service
        .post(
            "/api/filament/places",
            json!({ "name": "Rack A", "kind": "shelf" }),
        )
        .await;
    assert_eq!(status, 201, "{rack}");
    let rack = rack["code"].as_str().expect("code").to_string();
    red_spool(service, Some(&rack)).await;
    let second = red_spool(service, Some(&rack)).await;
    let (status, tagged) = service
        .post(
            &format!("/api/filament/spools/{second}/tags"),
            json!({ "value": "04A1B2C3" }),
        )
        .await;
    assert_eq!(status, 200, "{tagged}");
    imported(
        service,
        "filament_profiles",
        "old1",
        &red_spool(service, None).await,
    )
    .await;
    imported(service, "spoolman", "g1", &red_spool(service, None).await).await;
    sqlx::query("insert into printers (id, name, model) values (gen_random_uuid(), 'H3C', 'H3C')")
        .execute(&service.machines_pool)
        .await
        .expect("printer");
    service.get("/api/filament/places").await;
    let (status, body) = service
        .post(
            "/api/filament/reusable-spools",
            json!({ "name": "Bambu reusable", "empty_weight_grams": 240 }),
        )
        .await;
    assert_eq!(status, 201, "{body}");
    rack
}

fn placings(places: &Value) -> Vec<(String, String)> {
    places["locations"]
        .as_array()
        .expect("locations")
        .iter()
        .map(|location| {
            let text = location["text"].as_str().expect("text").to_string();
            (text, location["kind"].as_str().expect("kind").to_string())
        })
        .collect()
}

#[tokio::test]
async fn the_preview_compares_the_file_with_what_you_have_and_stores_nothing() {
    let service = service().await;
    let rack = workshop(&service).await;
    let before = stored(&service).await;

    let (status, preview) = service
        .post(
            PREVIEW,
            json!({ "source": "filament_profiles", "file": FILE }),
        )
        .await;
    assert_eq!(status, 200, "{preview}");
    assert_eq!(stored(&service).await, before, "nothing is stored");
    let duplicate = service
        .get(&format!("/api/filament/spools/{}", service.code(1).await))
        .await;
    assert_eq!(kinds(&duplicate), ["added"], "nor recorded in a history");

    assert_eq!(preview["file"]["source"], "filament_profiles");
    assert_eq!(preview["file"]["spools"], 5);
    assert_eq!(preview["file"]["prices"]["currency"], "USD");
    assert_eq!(
        preview["already_here"],
        json!([
            { "source_id": "old1", "code": service.code(3).await, "reason": "imported" },
            { "source_id": "t1", "code": service.code(2).await, "reason": "tag" },
        ]),
        "a record from Spoolman does not skip g1 from 3D Filament Profiles"
    );
    let red = &preview["filaments"][0];
    assert_eq!(red["source_ids"], json!(["n1"]));
    assert_eq!(red["match"]["kind"], "matched");
    assert_eq!(red["match"]["color"]["id"], BASIC_RED);
    assert_eq!(
        preview["likely_duplicates"],
        json!([{ "source_id": "n1", "yours": [
            { "code": service.code(1).await, "grams": 1000.0 },
            { "code": service.code(2).await, "grams": 1000.0 },
        ] }]),
        "the third and fourth came from imports, so they are not hand-added"
    );
    assert_eq!(preview["refills"][0]["empty_grams"], 240.0);
    assert_eq!(
        preview["refills"][0]["reusable_spools"][0]["name"],
        "Bambu reusable"
    );

    let places = &preview["places"];
    let kind = |text: &str, kind: &str| (text.to_string(), kind.to_string());
    assert_eq!(
        placings(places),
        [
            kind("rack a", "yours"),
            kind("H3C AMS 1", "on_printer"),
            kind("Garage", "new"),
        ]
    );
    assert_eq!(places["locations"][0]["place"]["code"], rack.as_str());
    assert_eq!(places["printer_destination"], Value::Null);
    assert_eq!(preview["summary"]["already_here"], 2);
    assert_eq!(preview["summary"]["places_to_create"], 1);
}

#[tokio::test]
async fn a_file_the_reader_cannot_read_is_refused_in_its_words() {
    let service = service().await;
    let (status, body) = service
        .post(PREVIEW, json!({ "source": "spoolman", "file": FILE }))
        .await;
    assert_eq!(status, 422, "{body}");
    let refusal = read(Source::Spoolman, FILE.as_bytes()).expect_err("the reader refuses the file");
    assert_eq!(body["error"], refusal.message());
}

#[tokio::test]
async fn an_app_and_its_id_for_a_spool_are_recorded_once() {
    let service = service().await;
    let code = red_spool(&service, None).await;
    imported(&service, "spoolman", "7", &code).await;
    let again = crate::owner_sql!(
        &service.pool,
        sqlx::query(
            "insert into spool_imports (source, source_id, spool_id) \
             select 'spoolman', '7', id from spools where code = $1",
        )
        .bind(&code),
        execute
    );
    assert!(again.is_err(), "the same app and id twice");
}
