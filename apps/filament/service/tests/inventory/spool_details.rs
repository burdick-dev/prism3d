//! Spools' own copies of the catalog (#123, custom spools): a new
//! spool is copied from its color in the size bought, spools already here are filled in at
//! startup, a newer catalog updates linked spools but never a value edited on one, and every list
//! reads the spool's values, not the catalog's.

use crate::support;

use filament_service::{Database, StartError};
use reqwest::Method;
use serde_json::Value;
use serde_json::json;
use support::BASIC_RED;
use support::OwnerDatabase;
use support::Service;
use support::kinds;
use support::service;
use support::service_on;
use support::start_again;
use uuid::Uuid;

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
    let (copy, edited): (Option<Value>, Value) = crate::owner_sql!(
        &service.pool,
        sqlx::query_as("select details, details_edited from spools where code = $1").bind(code),
        fetch_one
    )
    .expect("spool");
    (copy.unwrap_or(Value::Null), edited)
}

async fn edit(service: &Service, code: &str, edits: Value) {
    crate::owner_sql!(
        &service.pool,
        sqlx::query("update spools set details_edited = $2 where code = $1")
            .bind(code)
            .bind(edits),
        execute
    )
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
    assert_eq!(copy["credit"], support::BAMBU_BASIC_CREDIT);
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
    let database = OwnerDatabase::fresh().await;
    database.pool.migrate().await.expect("migrations");
    for (code, color, grams, bought_as) in [
        ("AA222", Some(BASIC_RED), 1000, "spool"),
        ("AA223", Some(RED_ALIAS), 1000, "refill"),
        ("AA224", Some(BASIC_RED), 750, "spool"),
        ("AA225", Some(SILK_GOLD), 750, "cardboard"),
        ("AA226", Some(GONE), 1000, "spool"),
        ("AA227", None, 1000, "spool"),
    ] {
        crate::owner_sql!(
            &database.pool,
            sqlx::query(
                "insert into spools (id, catalog_id, starting_weight_grams, remaining_weight_grams, \
                 bought_as, code) values ($1, $2, $3, $3, $4, $5)",
            )
            .bind(Uuid::new_v4())
            .bind(color.map(|color| color.parse::<Uuid>().unwrap()))
            .bind(grams)
            .bind(bought_as)
            .bind(code),
            execute
        )
        .expect("spool");
    }
    let service = service_on(database).await;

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
    let link: Option<Uuid> = crate::owner_sql!(
        &service.pool,
        sqlx::query_scalar("select catalog_id from spools where number = 5"),
        fetch_one
    )
    .expect("spool");
    assert_eq!(link, Some(GONE.parse().unwrap()), "and keeps its link");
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
    seed_older_copies(&service, &code).await;
    let gold = service.add(red(json!({ "color_id": SILK_GOLD }))).await;

    start_again(&service, newer_catalog()).await.unwrap();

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
    let changed: i64 = crate::owner_sql!(
        &service.pool,
        sqlx::query_scalar(
            "select count(distinct s.id) from spools s join spool_events e on e.spool_id = s.id \
             where s.details->>'catalog_version' = '2026.12.13.1' and e.kind = 'details_updated'",
        ),
        fetch_one
    )
    .expect("updated spools");
    assert_eq!(changed, 257, "every changed copy was stored and recorded");

    let (same, _) = stored(&service, &gold).await;
    assert_eq!(same["catalog_version"], "2026.12.13.1");
    let gold = service.get(&format!("/api/filament/spools/{gold}")).await;
    assert_eq!(kinds(&gold), ["added"], "only the version changed");
}

async fn seed_older_copies(service: &Service, code: &str) {
    let seed = match &service.pool {
        Database::Postgres(_) => {
            "insert into spools (id, catalog_id, starting_weight_grams, remaining_weight_grams, \
             bought_as, details) select $1, catalog_id, starting_weight_grams, \
             remaining_weight_grams, bought_as, details from spools where code = $2"
        }
        Database::Sqlite(_) => {
            "insert into spools (id, catalog_id, starting_weight_grams, remaining_weight_grams, \
             bought_as, details, code) select $1, catalog_id, starting_weight_grams, \
             remaining_weight_grams, bought_as, details, (select code from available_spool_code) \
             from spools where code = $2"
        }
    };
    for _ in 0..256 {
        crate::owner_sql!(
            &service.pool,
            sqlx::query(seed).bind(Uuid::new_v4()).bind(code),
            execute
        )
        .expect("older copy");
    }
}

#[tokio::test]
async fn the_catalog_restart_refuses_an_unreadable_copy_and_can_retry_after_repair() {
    let service = service().await;
    let code = service.add(red(json!({}))).await;
    let catalog = newer_catalog();
    crate::owner_sql!(
        &service.pool,
        sqlx::query("alter table spools rename column details to unavailable_details"),
        execute
    )
    .unwrap();

    assert!(matches!(
        start_again(&service, catalog.clone()).await,
        Err(StartError::Refused(_))
    ));

    crate::owner_sql!(
        &service.pool,
        sqlx::query("alter table spools rename column unavailable_details to details"),
        execute
    )
    .unwrap();
    start_again(&service, catalog).await.unwrap();
    assert_eq!(
        stored(&service, &code).await.0["color"]["name"],
        "Signal Red"
    );
}

#[tokio::test]
async fn the_catalog_restart_keeps_old_copies_if_their_history_cannot_be_written() {
    let service = service().await;
    let code = service.add(red(json!({}))).await;
    let catalog = newer_catalog();
    let before = stored(&service, &code).await;
    reject_catalog_history(&service.pool, true).await;

    assert!(matches!(
        start_again(&service, catalog.clone()).await,
        Err(StartError::Refused(_))
    ));
    assert_eq!(stored(&service, &code).await, before);

    reject_catalog_history(&service.pool, false).await;
    start_again(&service, catalog).await.unwrap();
    let stored = service.get(&format!("/api/filament/spools/{code}")).await;
    assert_eq!(stored["color"]["name"], "Signal Red");
    assert_eq!(kinds(&stored), ["added", "details_updated"]);
}

async fn reject_catalog_history(database: &Database, reject: bool) {
    let statement = match (database, reject) {
        (Database::Postgres(_), true) => {
            "alter table spool_events add constraint reject_catalog_history
             check (kind <> 'details_updated') not valid"
        }
        (Database::Postgres(_), false) => {
            "alter table spool_events drop constraint reject_catalog_history"
        }
        // SQLite cannot add a CHECK to an existing table; reject the same insert via a trigger.
        (Database::Sqlite(_), true) => {
            "create trigger reject_catalog_history before insert on spool_events
             when new.kind = 'details_updated'
             begin select raise(abort, 'rejected catalog history'); end"
        }
        (Database::Sqlite(_), false) => "drop trigger reject_catalog_history",
    };
    crate::owner_sql!(database, sqlx::query(statement), execute)
        .expect("change the catalog history failure fixture");
}

#[tokio::test]
async fn the_same_catalog_or_an_empty_one_changes_no_copy() {
    let service = service().await;
    let code = service.add(red(json!({}))).await;
    let (before, _) = stored(&service, &code).await;

    start_again(&service, test_support::catalog().to_path_buf())
        .await
        .unwrap();
    start_again(&service, "/nonexistent/catalog".into())
        .await
        .unwrap();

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
