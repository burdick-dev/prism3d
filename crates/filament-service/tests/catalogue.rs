//! The catalogue as the app asks for it, from a small Open Filament Database snapshot.

use std::path::PathBuf;

use filament_service::Settings;
use serde_json::Value;

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(name)
}

fn settings(database_url: &str, catalogue: PathBuf) -> Settings {
    Settings {
        database_url: database_url.to_string(),
        bind: "127.0.0.1:0".parse().expect("address"),
        catalogue,
        web_root: "/nonexistent/web".into(),
    }
}

async fn get(address: &str, path: &str) -> (u16, Value) {
    let response = reqwest::get(format!("http://{address}{path}"))
        .await
        .expect("request");
    let status = response.status().as_u16();
    let body = response.json().await.unwrap_or(Value::Null);
    (status, body)
}

#[tokio::test]
async fn it_answers_the_catalogue_page_and_a_filament_page_with_the_credit() {
    let postgres = test_support::migrated_by_prism3d().await;
    let catalogue = fixture("../filament/tests/fixtures/ofd.json");
    let (listener, router) = filament_service::start(&settings(&postgres.url, catalogue))
        .await
        .expect("start");
    let address = listener.local_addr().expect("address").to_string();
    tokio::spawn(filament_service::serve(listener, router));

    let (status, overview) = get(&address, "/api/filament/catalogue").await;
    assert_eq!(status, 200);
    assert_eq!(overview["version"], "2026.12.10");
    assert_eq!(overview["filament_count"], 3);
    assert_eq!(overview["brand_count"], 2);
    assert_eq!(overview["materials"][0]["name"], "PLA");
    assert_eq!(overview["brands"][0]["id"], "brand-bambu");
    assert_eq!(overview["colours"][0], "red");
    let credit = overview["attribution"].as_str().expect("credit");
    assert!(credit.contains("Open Filament Database"), "{credit}");

    let (status, page) = get(
        &address,
        "/api/filament/catalogue/filaments?q=bambu&trait=silk&colour=purple&limit=10",
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(page["total"], 1);
    assert_eq!(page["attribution"], credit);
    let card = &page["filaments"][0];
    assert_eq!(card["id"], "bambu-pla-silk");
    assert_eq!(card["brand"], "Bambu Lab");
    assert_eq!(card["colour_count"], 2);
    assert_eq!(card["nozzle"], Value::Null);

    let (status, detail) = get(
        &address,
        "/api/filament/catalogue/filaments/bambu-pla-basic",
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(detail["attribution"], credit);
    let filament = &detail["filament"];
    assert_eq!(filament["name"], "PLA Basic");
    assert_eq!(filament["drying"]["hours"], 8.0);
    assert_eq!(filament["colours"][0]["transmission_distance"], 1.6);
    assert_eq!(filament["sizes"][0]["empty_spool_weight"], 250.0);
    assert_eq!(filament["sizes"][0]["stores"][1], "Other Shop");
    assert_eq!(
        filament["colours"][1]["sizes"][0]["stores"][1]["url"],
        "https://example.test/other/jade"
    );
    assert_eq!(filament.get("search"), None);

    let (status, _) = get(&address, "/api/filament/catalogue/filaments/unknown").await;
    assert_eq!(status, 404);
    let (status, _) = get(&address, "/api/filament/catalogue/filaments?colour=teal").await;
    assert_eq!(status, 400);
}

#[tokio::test]
async fn it_refuses_to_start_on_a_snapshot_it_cannot_read() {
    // The catalogue is read before the database is touched, so no database is needed here.
    for unreadable in [fixture("Cargo.toml"), fixture("tests")] {
        let refused = filament_service::start(&settings("not a database url", unreadable)).await;
        let message = refused.expect_err("refused");
        assert!(message.starts_with("catalogue unreadable"), "{message}");
    }
}
