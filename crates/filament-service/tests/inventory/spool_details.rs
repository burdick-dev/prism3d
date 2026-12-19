//! Spools' own copies of the catalog (#123, custom spools), against a disposable Postgres: a new
//! spool is copied from its color in the size bought, spools already here are filled in at
//! startup, a newer catalog updates linked spools but never a value edited on one, and every list
//! reads the spool's values, not the catalog's.

use crate::support;

use filament_service::MIGRATION_HISTORY;
use reqwest::Method;
use serde_json::Value;
use serde_json::json;
use support::BASIC_RED;
use support::Service;
use support::kinds;
use support::service;
use support::service_on;
use support::start_again;

/// OpenPrintTag's id for Basic Red.
const RED_ALIAS: &str = "7a1d0c2e-0002-4000-8000-000000000001";
/// Bambu Lab PLA Silk+ in Gold, sold in one size.
const SILK_GOLD: &str = "0f6c2f6e-0001-4000-8000-000000000003";
/// Prusament PETG in Prusa Orange, with data sheet results.
const PETG_ORANGE: &str = "0f6c2f6e-0001-4000-8000-000000000005";
/// A color no catalog has.
const GONE: &str = "9f1c0d6e-0001-4000-8000-0000000000ff";

fn red(extra: Value) -> Value {
    let mut form = json!({
        "color_id": BASIC_RED,
        "starting_weight_grams": 1000,
        "bought_as": "spool",
    });
    form.as_object_mut()
        .expect("form")
        .extend(extra.as_object().expect("extra").clone());
    form
}

/// The copy stored on spool `code`, and the values edited on it.
async fn stored(service: &Service, code: &str) -> (Value, Value) {
    let (copy, edited): (Option<Value>, Value) =
        sqlx::query_as("select details, details_edited from spools where code = $1")
            .bind(code)
            .fetch_one(&service.pool)
            .await
            .expect("spool");
    (copy.unwrap_or(Value::Null), edited)
}

async fn edit(service: &Service, code: &str, edits: Value) {
    sqlx::query("update spools set details_edited = $2 where code = $1")
        .bind(code)
        .bind(edits)
        .execute(&service.pool)
        .await
        .expect("edit");
}

/// A catalog folder of the test catalog's schema with `rows`, at `version`.
fn catalog(name: &str, rows: &str, version: &str) -> std::path::PathBuf {
    let folder = std::env::temp_dir().join(format!(
        "prism3d-details-{name}-{}-{}",
        std::process::id(),
        uuid::Uuid::new_v4()
    ));
    test_support::write_catalog(&folder, test_support::CATALOG_SCHEMA, rows);
    let manifest = folder.join("manifest.json");
    let text = std::fs::read_to_string(&manifest).expect("manifest");
    let text = text.replace("2026.12.12.1", version);
    std::fs::write(&manifest, text).expect("manifest");
    folder
}

/// The test catalog a day later: Basic Red's hex, name and bed temperatures have changed.
fn newer_catalog() -> std::path::PathBuf {
    let rows = test_support::CATALOG_ROWS
        .replace("'Red', '#C12E1F'", "'Signal Red', '#B02A1C'")
        .replace("190.0, 230.0, 35.0, 45.0", "190.0, 230.0, 40.0, 50.0");
    assert_ne!(rows, test_support::CATALOG_ROWS);
    catalog("newer", &rows, "2026.12.13.1")
}

#[tokio::test]
async fn a_new_spool_carries_a_copy_of_its_color_in_the_size_bought() {
    let service = service().await;
    let spool = service.add(red(json!({}))).await;
    let refill = service
        .add(red(json!({
            "bought_as": "refill",
            "size": { "weight": 1000, "diameter": 1.75, "refill": true },
        })))
        .await;

    let (copy, edited) = stored(&service, &spool).await;
    assert_eq!(copy["schema"], 1);
    assert_eq!(copy["catalog_version"], "2026.12.12.1");
    assert_eq!(copy["brand"], "Bambu Lab");
    assert_eq!(copy["filament"]["name"], "PLA Basic");
    assert_eq!(copy["color"]["hex"], "#C12E1F");
    assert_eq!(copy["color"]["id"], BASIC_RED);
    assert_eq!(copy["size"]["empty_spool_weight"], 250.0);
    assert_eq!(copy["size"]["refill"], false);
    assert!(
        copy["credit"]
            .as_str()
            .is_some_and(|c| c.contains("Open Filament Database"))
    );
    assert_eq!(edited, json!({}));
    let text = copy.to_string();
    for link in ["example.test", "/media/", "/swatch/"] {
        assert!(
            !text.contains(link),
            "no links or photos are copied: {text}"
        );
    }

    let (copy, _) = stored(&service, &refill).await;
    assert_eq!(copy["size"]["refill"], true);
    assert_eq!(copy["size"]["empty_spool_weight"], Value::Null);
}

#[tokio::test]
async fn an_unedited_linked_spool_reads_as_its_catalog_color_everywhere() {
    let service = service().await;
    let code = service.add(red(json!({}))).await;
    let catalog = service
        .get(&format!("/api/filament/catalog/colors/{BASIC_RED}"))
        .await;
    let (filament, color) = (&catalog["filament"], &catalog["color"]);

    let shelf = service.get("/api/filament/spools").await;
    let group = &shelf["groups"][0];
    assert_eq!(group["filament"]["id"], filament["id"]);
    assert_eq!(group["filament"]["brand"], filament["brand"]["name"]);
    assert_eq!(group["filament"]["name"], filament["name"]);
    assert_eq!(group["filament"]["material"], filament["material"]);
    assert_eq!(group["filament"]["diameters"], filament["diameters"]);
    assert_eq!(group["filament"]["drying"], filament["drying"]);
    let listed = &group["spools"][0]["color"];
    for field in ["id", "name", "hex", "hexes", "transmission_distance"] {
        assert_eq!(listed[field], color[field], "{field}");
    }

    let spool = service.get(&format!("/api/filament/spools/{code}")).await;
    assert_eq!(spool["color"], *listed);
    assert_eq!(spool["filament"]["density"], filament["density"]);
    let places = service.get("/api/filament/places").await;
    assert_eq!(places["not_placed"][0]["color"], *listed);
    let untagged = service.get("/api/filament/spools/untagged").await;
    assert_eq!(untagged["spools"][0]["name"], "Red PLA Basic");
    assert_eq!(untagged["spools"][0]["color_id"], BASIC_RED);
}

#[tokio::test]
async fn a_spool_answers_its_filaments_data_sheet_from_its_copy() {
    let service = service().await;
    let code = service
        .add(
            json!({ "color_id": PETG_ORANGE, "starting_weight_grams": 1000, "bought_as": "spool" }),
        )
        .await;
    let catalog = service
        .get("/api/filament/catalog/filaments/prusa-petg")
        .await;
    let spool = service.get(&format!("/api/filament/spools/{code}")).await;
    assert_eq!(spool["datasheet"], catalog["filament"]["datasheet"]);
    assert_eq!(spool["datasheet"].as_array().map(Vec::len), Some(6));
}

#[tokio::test]
async fn every_list_shows_the_values_edited_on_a_spool() {
    let service = service().await;
    let code = service.add(red(json!({}))).await;
    edit(
        &service,
        &code,
        json!({ "color.name": "Brick", "color.hex": "#8A3B2B" }),
    )
    .await;

    let shelf = service.get("/api/filament/spools").await;
    let listed = &shelf["groups"][0]["spools"][0]["color"];
    assert_eq!(
        (listed["name"].clone(), listed["hex"].clone()),
        (json!("Brick"), json!("#8A3B2B"))
    );
    let spool = service.get(&format!("/api/filament/spools/{code}")).await;
    assert_eq!(spool["color"]["name"], "Brick");
    let places = service.get("/api/filament/places").await;
    assert_eq!(places["not_placed"][0]["color"]["name"], "Brick");
    let untagged = service.get("/api/filament/spools/untagged").await;
    assert_eq!(untagged["spools"][0]["name"], "Brick PLA Basic");
    service.tag(&code, "A1B2C3").await;
    let slot = service
        .get("/api/filament/printer-slot?tag_kind=bambu_rfid&tag=a1b2c3")
        .await;
    assert_eq!(slot["spool"]["color_name"], "Brick");

    let (status, _) = service
        .send(
            Method::POST,
            &format!("/api/filament/spools/{code}/used-up"),
            None,
        )
        .await;
    assert_eq!(status, 200);
    let used_up = service.get("/api/filament/spools/used-up").await;
    assert_eq!(used_up["spools"][0]["color"]["name"], "Brick");
}

#[tokio::test]
async fn a_drying_run_names_its_spools_by_their_own_values() {
    let service = service().await;
    let code = service.add(red(json!({}))).await;
    edit(&service, &code, json!({ "color.name": "Brick" })).await;
    let (status, body) = service
        .post(
            "/api/filament/drying",
            json!({
                "spools": [code],
                "temperature_celsius": 55,
                "hours": 8,
                "started_at": "2026-12-01T10:00:00Z",
                "notes": "Kitchen oven",
            }),
        )
        .await;
    assert_eq!(status, 201, "{body}");
    let spool = service.get(&format!("/api/filament/spools/{code}")).await;
    assert_eq!(spool["drying"][0]["spools"][0]["color"], "Brick");
}

#[tokio::test]
async fn spools_already_here_are_copied_from_the_catalog_when_the_service_starts() {
    let postgres = test_support::migrated_by_prism3d().await;
    let mut migrator = sqlx::migrate!("./migrations");
    migrator.dangerous_set_table_name(MIGRATION_HISTORY);
    migrator.run(&postgres.pool).await.expect("migrations");
    for (color, grams, bought_as) in [
        (Some(BASIC_RED), 1000, "spool"),
        (Some(RED_ALIAS), 1000, "refill"),
        (Some(BASIC_RED), 750, "spool"),
        (Some(SILK_GOLD), 750, "cardboard"),
        (Some(GONE), 1000, "spool"),
        (None, 1000, "spool"),
    ] {
        sqlx::query(
            "insert into spools (id, catalog_id, starting_weight_grams, remaining_weight_grams, \
             bought_as) values (gen_random_uuid(), $1::uuid, $2, $2, $3)",
        )
        .bind(color)
        .bind(grams)
        .bind(bought_as)
        .execute(&postgres.pool)
        .await
        .expect("spool");
    }
    let service = service_on(postgres).await;

    let (red, _) = stored(&service, &service.code(1).await).await;
    assert_eq!(
        red["size"]["empty_spool_weight"], 250.0,
        "the 1 kg spool size"
    );
    let (alias, _) = stored(&service, &service.code(2).await).await;
    assert_eq!(
        alias["color"]["id"], BASIC_RED,
        "an alias is copied as the color it names"
    );
    assert_eq!(alias["size"]["refill"], true);
    let (sizeless, _) = stored(&service, &service.code(3).await).await;
    assert_eq!(sizeless["color"]["name"], "Red");
    assert_eq!(
        sizeless["size"]["weight"],
        Value::Null,
        "no size weighs 750 g"
    );
    let (gold, _) = stored(&service, &service.code(4).await).await;
    assert_eq!(gold["size"]["weight"], 1000.0, "Gold's only size");
    let (gone, _) = stored(&service, &service.code(5).await).await;
    assert_eq!(gone, Value::Null, "a color the catalog lacks keeps no copy");
    let link: Option<String> =
        sqlx::query_scalar("select catalog_id::text from spools where number = 5")
            .fetch_one(&service.pool)
            .await
            .expect("spool");
    assert_eq!(link.as_deref(), Some(GONE), "and keeps its link");
    let (none, _) = stored(&service, &service.code(6).await).await;
    assert_eq!(none, Value::Null);

    let shelf = service.get("/api/filament/spools").await;
    let last = shelf["groups"]
        .as_array()
        .expect("groups")
        .last()
        .expect("group")
        .clone();
    assert_eq!(last["filament"], Value::Null);
    let codes: Vec<String> = last["spools"]
        .as_array()
        .expect("spools")
        .iter()
        .map(|spool| spool["code"].as_str().expect("code").to_string())
        .collect();
    assert_eq!(codes, [service.code(5).await, service.code(6).await]);
    let first = service
        .get(&format!("/api/filament/spools/{}", service.code(1).await))
        .await;
    assert!(kinds(&first).is_empty());
}

#[tokio::test]
async fn a_newer_catalog_updates_linked_spools_but_not_values_edited_on_them() {
    let service = service().await;
    let code = service.add(red(json!({}))).await;
    edit(&service, &code, json!({ "color.name": "Brick" })).await;
    // Enough older copies to span two batches, in addition to the original spool.
    sqlx::query(
        "insert into spools (id, catalog_id, starting_weight_grams, remaining_weight_grams, \
         bought_as, details) select gen_random_uuid(), catalog_id, starting_weight_grams, \
         remaining_weight_grams, bought_as, details from spools cross join generate_series(1, 256) \
         where code = $1",
    )
    .bind(&code)
    .execute(&service.pool)
    .await
    .expect("older copies");
    let gold = service.add(red(json!({ "color_id": SILK_GOLD }))).await;

    start_again(&service, newer_catalog()).await;

    let (copy, edited) = stored(&service, &code).await;
    assert_eq!(copy["catalog_version"], "2026.12.13.1");
    assert_eq!(copy["color"]["name"], "Signal Red");
    assert_eq!(copy["color"]["hex"], "#B02A1C");
    assert_eq!(copy["filament"]["bed"], json!({ "min": 40.0, "max": 50.0 }));
    assert_eq!(edited, json!({ "color.name": "Brick" }));
    let spool = service.get(&format!("/api/filament/spools/{code}")).await;
    assert_eq!(spool["color"]["name"], "Brick", "the edit still wins");
    assert_eq!(
        spool["color"]["hex"], "#B02A1C",
        "the rest follows the catalog"
    );
    let history = spool["history"].as_array().expect("history");
    let updated = history
        .iter()
        .find(|event| event["kind"] == "details_updated")
        .expect("details_updated");
    assert_eq!(
        updated["detail"],
        json!({
            "fields": ["filament.bed", "color.name", "color.hex"],
            "catalog_version": "2026.12.13.1",
        })
    );
    let changed: i64 = sqlx::query_scalar(
        "select count(distinct s.id) from spools s join spool_events e on e.spool_id = s.id \
         where s.details->>'catalog_version' = '2026.12.13.1' and e.kind = 'details_updated'",
    )
    .fetch_one(&service.pool)
    .await
    .expect("updated spools");
    assert_eq!(changed, 257, "every changed copy was stored and recorded");

    let (same, _) = stored(&service, &gold).await;
    assert_eq!(same["catalog_version"], "2026.12.13.1");
    let gold = service.get(&format!("/api/filament/spools/{gold}")).await;
    assert_eq!(kinds(&gold), ["added"], "only the version changed");
}

#[tokio::test]
async fn the_same_catalog_or_an_empty_one_changes_no_copy() {
    let service = service().await;
    let code = service.add(red(json!({}))).await;
    let (before, _) = stored(&service, &code).await;

    start_again(&service, test_support::catalog().to_path_buf()).await;
    start_again(&service, "/nonexistent/catalog".into()).await;

    let (after, _) = stored(&service, &code).await;
    assert_eq!(after, before);
    let spool = service.get(&format!("/api/filament/spools/{code}")).await;
    assert_eq!(kinds(&spool), ["added"]);
}

#[tokio::test]
async fn an_edit_that_no_longer_fits_its_copy_is_left_out_and_the_copy_shown() {
    let service = service().await;
    let code = service.add(red(json!({}))).await;
    edit(&service, &code, json!({ "color.hex": 12 })).await;

    let spool = service.get(&format!("/api/filament/spools/{code}")).await;
    assert_eq!(spool["color"]["name"], "Red");
    assert_eq!(spool["color"]["hex"], "#C12E1F");
}

#[tokio::test]
async fn a_copy_taken_before_keeps_no_swatch_and_neither_does_a_change_made_to_it() {
    let postgres = test_support::migrated_by_prism3d().await;
    let mut before = sqlx::migrate!("./migrations");
    before.dangerous_set_table_name(MIGRATION_HISTORY);
    before
        .run_to(18, &postgres.pool)
        .await
        .expect("migrations to 0018");
    // A spool of a color the catalog no longer has, so no catalog refreshes its copy.
    let details = json!({
        "schema": 1,
        "brand": "Bambu Lab",
        "filament": { "name": "PLA" },
        "color": {
            "name": "Jade White",
            "hex": "#ECEADE",
            "measured_hex": "#EAE8DC",
            "measured_transmission_distance": 1.2,
            "sources": { "hex": "filamentcolors" }
        },
        "sizes": []
    });
    let edited = json!({ "color.measured_hex": "#FFFFFF", "color.name": "Jade" });
    sqlx::query(
        "insert into spools (id, catalog_id, starting_weight_grams, remaining_weight_grams, \
         bought_as, details, details_edited) \
         values (gen_random_uuid(), $1::uuid, 1000, 1000, 'spool', $2, $3)",
    )
    .bind(GONE)
    .bind(&details)
    .bind(&edited)
    .execute(&postgres.pool)
    .await
    .expect("spool");
    let service = service_on(postgres).await;

    let (color, edits): (Value, Value) =
        sqlx::query_as("select details -> 'color', details_edited from spools")
            .fetch_one(&service.pool)
            .await
            .expect("spool");
    assert_eq!(color.get("measured_hex"), None, "{color}");
    assert_eq!(color.get("measured_transmission_distance"), None, "{color}");
    assert_eq!(color["hex"], "#ECEADE");
    assert_eq!(edits, json!({ "color.name": "Jade" }));
}
