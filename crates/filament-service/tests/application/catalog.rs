//! The catalog as the app asks for it, answered from the test catalog (ADR 0018).

use std::path::{Path, PathBuf};
use std::process::Command;

use filament::catalog::Unreadable;
use filament_service::CatalogRefused;
use filament_service::Settings;
use serde_json::Value;

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(name)
}

/// The credit the test catalog's licences ask for: the Open Filament Database, which the catalog
/// starts from, then every other source it holds, and no source it does not hold.
const CREDIT: &str = "Catalog data from the Open Filament Database (SimplyPrint, MIT, \
    https://openfilamentdatabase.org), makers' own technical data sheets, each linked from its \
    filament (gathered by burdick-dev, MIT, \
    https://github.com/burdick-dev/prism3d-filament-catalog) and OpenPrintTag (Prusa Research, \
    MIT, https://openprinttag.org). Each value names the catalog it came from. Wrong color or \
    setting? Correct it at that catalog.";

fn test_catalog() -> PathBuf {
    test_support::catalog().to_path_buf()
}

fn settings(database_url: &str, catalog: PathBuf) -> Settings {
    Settings {
        mode: filament_service::Mode::Bundled,
        database_url: database_url.to_string(),
        public_url: "https://prism3d.example".into(),
        bind: "127.0.0.1:0".parse().expect("address"),
        catalog,
        web_root: "/nonexistent/web".into(),
        tailscale_api: filament_service::DEFAULT_TAILSCALE_API.into(),
    }
}

async fn get(address: &str, path: &str) -> (u16, Value) {
    let response = reqwest::Client::new()
        .get(format!("http://{address}{path}"))
        .header("x-prism3d-role", "guest")
        .send()
        .await
        .expect("request");
    let status = response.status().as_u16();
    let body = response.json().await.unwrap_or(Value::Null);
    (status, body)
}

#[tokio::test]
async fn it_answers_the_catalog_page_and_a_filament_page_with_the_credit() {
    let postgres = test_support::migrated_by_prism3d().await;
    let catalog = test_catalog();
    let (listener, router) = filament_service::start(&settings(&postgres.url, catalog))
        .await
        .expect("start");
    let address = listener.local_addr().expect("address").to_string();
    tokio::spawn(filament_service::serve(listener, router));

    let (status, overview) = get(&address, "/api/filament/catalog").await;
    assert_eq!(status, 200);
    assert_eq!(overview["version"], "2026.12.12.1");
    assert_eq!(overview["filament_count"], 5);
    assert_eq!(overview["brand_count"], 4);
    assert_eq!(overview["materials"][0]["name"], "PLA");
    assert_eq!(overview["brands"][0]["id"], "brand-bambu");
    assert_eq!(overview["colors"][0], "red");
    assert_eq!(overview["attribution"], CREDIT);

    let (status, page) = get(
        &address,
        "/api/filament/catalog/filaments?q=bambu&trait=silk&color=purple&limit=10",
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(page["total"], 1);
    assert_eq!(page["attribution"], CREDIT);
    let card = &page["filaments"][0];
    assert_eq!(card["id"], "bambu-pla-silk");
    assert_eq!(card["brand"], "Bambu Lab");
    assert_eq!(card["color_count"], 2);
    assert_eq!(card["nozzle"], Value::Null);

    let (status, detail) = get(&address, "/api/filament/catalog/filaments/bambu-pla-basic").await;
    assert_eq!(status, 200);
    assert_eq!(detail["attribution"], CREDIT);
    let filament = &detail["filament"];
    assert_eq!(filament["name"], "PLA Basic");
    assert_eq!(filament["drying"]["hours"], 8.0);
    assert_eq!(filament["colors"][3]["name"], "Red");
    assert_eq!(filament["colors"][3]["transmission_distance"], 1.6);
    assert_eq!(filament["sizes"][0]["weight"], 1000.0);
    assert_eq!(filament["sizes"][0]["empty_spool_weight"], 250.0);
    assert_eq!(
        filament["sizes"][0]["sources"]["empty_spool_weight"],
        "ofdb"
    );
    assert_eq!(filament["sizes"][0]["stores"][1], "Other Shop");
    assert_eq!(
        filament["colors"][1]["sizes"][0]["stores"][1]["url"],
        "https://example.test/other/jade"
    );
    assert_eq!(filament.get("search"), None);
    assert_eq!(filament["sources"]["density"], "ofdb");
    assert_eq!(filament["sources"]["chamber"], "openprinttag");

    let (status, page) = get(
        &address,
        "/api/filament/catalog/colors/0f6c2f6e-0001-4000-8000-000000000001",
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(page["attribution"], CREDIT);
    assert_eq!(page["filament"]["id"], "bambu-pla-basic");
    assert_eq!(page["color"]["name"], "Red");
    assert_eq!(page["color"]["sources"]["pantone"], "openprinttag");
    // FilamentColors.xyz's swatches are no longer in the catalog, so a color carries none.
    assert!(page["color"].get("measured").is_none());
    assert_eq!(page["owned"], 0);
    let (status, _) = get(&address, "/api/filament/catalog/colors/unknown").await;
    assert_eq!(status, 404);

    let (status, _) = get(&address, "/api/filament/catalog/filaments/unknown").await;
    assert_eq!(status, 404);
    let (status, _) = get(&address, "/api/filament/catalog/filaments?color=teal").await;
    assert_eq!(status, 400);
}

#[tokio::test]
async fn a_makers_data_sheet_wins_the_values_it_has_and_each_result_names_its_catalog() {
    let postgres = test_support::migrated_by_prism3d().await;
    let catalog = test_catalog();
    let (listener, router) = filament_service::start(&settings(&postgres.url, catalog))
        .await
        .expect("start");
    let address = listener.local_addr().expect("address").to_string();
    tokio::spawn(filament_service::serve(listener, router));

    let (status, detail) = get(&address, "/api/filament/catalog/filaments/prusa-petg").await;
    assert_eq!(status, 200);
    let petg = &detail["filament"];
    assert_eq!(petg["nozzle"]["min"], 230.0);
    assert_eq!(petg["sources"]["nozzle"], "maker");
    assert_eq!(petg["sources"]["bed"], "ofdb");
    assert_eq!(petg["datasheet"][0]["source"], "maker");
    assert_eq!(petg["datasheet"][2]["source"], "ofdb");
    let doubted = &petg["errata"][1];
    assert_eq!(doubted["property"], "tensile_modulus");
    assert_eq!(doubted["kind"], "doubted");
    assert_eq!(doubted["source"], "maker");
    assert_eq!(petg["errata"][2]["value"], serde_json::Value::Null);
    assert_eq!(detail["attribution"], CREDIT);
}

#[tokio::test]
async fn a_filament_page_carries_its_types_defaults_each_naming_the_type_it_was_taken_for() {
    let postgres = test_support::migrated_by_prism3d().await;
    let catalog = test_catalog();
    let (listener, router) = filament_service::start(&settings(&postgres.url, catalog))
        .await
        .expect("start");
    let address = listener.local_addr().expect("address").to_string();
    tokio::spawn(filament_service::serve(listener, router));

    let (status, detail) = get(&address, "/api/filament/catalog/filaments/bambu-pla-silk").await;
    assert_eq!(status, 200);
    let silk = &detail["filament"]["type"];
    assert_eq!(silk["id"], "silk-pla");
    assert_eq!(silk["name"], "Silk PLA");
    assert_eq!(silk["base"], "PLA");
    assert_eq!(silk["trait"], "Silk");
    let drying = &silk["values"]["drying_temp"];
    assert_eq!(drying["default"]["min"], 45.0);
    assert_eq!(drying["usual"]["max"], 60.0);
    assert_eq!(drying["from_type"]["name"], "PLA");
    assert_eq!(drying["source"], "table");
    assert_eq!(drying["url"], "https://example.test/guide/drying");
    assert_eq!(silk["values"]["nozzle"]["source"], "catalog");
    assert_eq!(silk["values"]["nozzle"]["count"], 12);
    // "Not needed" is an explicit null, not a missing field.
    assert_eq!(silk["values"]["chamber"].get("default"), Some(&Value::Null));

    let (status, polymaker) = get(
        &address,
        "/api/filament/catalog/filaments/d21a7b92-1449-50cd-a5a5-6765c1c91bc9",
    )
    .await;
    assert_eq!(status, 200);
    // A filament with no type says so, rather than leaving the field out.
    assert_eq!(polymaker["filament"].get("type"), Some(&Value::Null));
}

#[tokio::test]
async fn a_search_too_long_to_answer_cheaply_is_refused_with_words_to_show() {
    let postgres = test_support::migrated_by_prism3d().await;
    let (listener, router) = filament_service::start(&settings(&postgres.url, test_catalog()))
        .await
        .expect("start");
    let address = listener.local_addr().expect("address").to_string();
    tokio::spawn(filament_service::serve(listener, router));

    let words = ["pla"; 13].join("+");
    let (status, refused) = get(
        &address,
        &format!("/api/filament/catalog/filaments?q={words}"),
    )
    .await;
    assert_eq!(status, 422);
    assert_eq!(refused["error"], "Search for at most 12 words.");
}

#[tokio::test]
async fn it_refuses_to_start_on_a_catalog_it_cannot_read() {
    // The catalog is read before the database is touched, so no database is needed here.
    let made =
        Folder(std::env::temp_dir().join(format!("filament-catalog-{}", std::process::id())));
    let folder = made.0.clone();
    std::fs::create_dir_all(&folder).expect("folder");
    test_support::pack_catalog(&folder, b"not a database");
    let schema = Folder(folder.with_extension("schema"));
    let changed = test_support::CATALOG_SCHEMA.replace(
        "CREATE INDEX filaments_material on filaments(material);",
        "",
    );
    test_support::write_catalog(&schema.0, &changed, test_support::CATALOG_ROWS);
    let unreadable = [
        (folder.clone(), "filament catalog unreadable: "),
        (
            schema.0.clone(),
            "filament catalog unreadable: the catalog's schema is not the one this Prism3D reads",
        ),
    ];
    for (catalog, expected) in unreadable {
        let refused = filament_service::start(&settings("not a database url", catalog)).await;
        let message = refused.expect_err("refused").to_string();
        assert!(message.starts_with(expected), "{message}");
    }
}

fn check_catalog(folder: &Path) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_filament-service"))
        .arg("check-catalog")
        .arg(folder)
        .env_remove("DATABASE_URL")
        .env("RUST_LOG", "info")
        .output()
        .expect("run the image build check")
}

#[tokio::test]
async fn a_catalog_query_failure_is_diagnosed_at_build_time_but_private_over_http() {
    // SQLite permits a blob in a text column. This passes the schema check but the
    // overview cannot read the brand name as text.
    let folder =
        Folder(std::env::temp_dir().join(format!("filament-catalog-brand-{}", std::process::id())));
    let rows = format!(
        "{}\nupdate brands set name = X'FF' where id = 'brand-bambu';",
        test_support::CATALOG_ROWS
    );
    test_support::write_catalog(&folder.0, test_support::CATALOG_SCHEMA, &rows);

    let check = check_catalog(&folder.0);
    let log = String::from_utf8_lossy(&check.stdout);
    assert_eq!(check.status.code(), Some(1), "{log}");
    assert!(
        log.contains("filament catalog unreadable: filament catalog query failed:"),
        "{log}"
    );

    let postgres = test_support::migrated_by_prism3d().await;
    let (listener, router) = filament_service::start(&settings(&postgres.url, folder.0.clone()))
        .await
        .expect("start");
    let address = listener.local_addr().expect("address").to_string();
    tokio::spawn(filament_service::serve(listener, router));
    let (status, body) = get(&address, "/api/filament/catalog").await;
    assert_eq!(status, 500);
    assert_eq!(
        body,
        serde_json::json!({ "error": "The filament service could not read its catalog." })
    );
    let (status, detail) = get(&address, "/api/filament/catalog/filaments/prusa-petg").await;
    assert_eq!(status, 200);
    assert_eq!(detail["filament"]["name"], "PETG");
}

#[test]
fn the_image_build_checks_the_catalog_it_bundles() {
    let check = check_catalog(test_support::catalog());
    let log = String::from_utf8_lossy(&check.stdout);
    assert!(check.status.success(), "{log}");
    assert!(
        log.contains("filament catalog 2026.12.12.1: 5 filaments from 4 brands"),
        "{log}"
    );
    let missing = filament_service::check_catalog(&fixture("no-catalog-here"));
    assert!(matches!(missing, Err(CatalogRefused::Missing(_))));
    // An erratum the page could not read, which a running service would skip, fails the build.
    let errata = Folder(
        std::env::temp_dir().join(format!("filament-catalog-errata-{}", std::process::id())),
    );
    let rows = test_support::CATALOG_ROWS.replacen("'bed', NULL, 160.0,", "'bed', NULL, 'hot',", 1);
    test_support::write_catalog(&errata.0, test_support::CATALOG_SCHEMA, &rows);
    let refused = filament_service::check_catalog(&errata.0);
    assert!(
        matches!(
            &refused,
            Err(CatalogRefused::Unreadable(Unreadable::Rows { place, .. })) if place == "errata.value"
        ),
        "{refused:?}"
    );
}

#[test]
fn a_catalog_with_a_result_it_cannot_show_is_refused() {
    let refusals = [
        (
            "'ISO 178', 'maker', NULL, NULL, 1, 'moulded');",
            "'ISO 178', 'maker', NULL, NULL, 1, 'extruded');",
            "filament catalog unreadable: measurements.made names ways this Prism3D does not know",
        ),
        (
            "'flexural_strength', NULL, 68.0,",
            "'flexural_strength', NULL, NULL,",
            "filament catalog unreadable: measurements has results with neither a value nor a range",
        ),
        (
            "'maker', 1900.0, 2100.0, 0, 'printed');",
            "'maker', 2100.0, 1900.0, 0, 'printed');",
            "filament catalog unreadable: measurements has ranges whose lowest is above their highest",
        ),
    ];
    for (at, (row, changed, expected)) in refusals.into_iter().enumerate() {
        let folder = Folder(std::env::temp_dir().join(format!(
            "filament-catalog-results-{}-{at}",
            std::process::id()
        )));
        assert!(test_support::CATALOG_ROWS.contains(row), "{row}");
        let rows = test_support::CATALOG_ROWS.replacen(row, changed, 1);
        test_support::write_catalog(&folder.0, test_support::CATALOG_SCHEMA, &rows);
        let refused = filament_service::check_catalog(&folder.0)
            .expect_err("refused")
            .to_string();
        assert!(refused.starts_with(expected), "{refused}");
    }
}

/// A folder the test made, removed when the test ends, whether it passes or fails.
struct Folder(std::path::PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
