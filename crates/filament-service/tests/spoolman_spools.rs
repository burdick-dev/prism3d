//! Listing spools and reading one through the Spoolman-compatible API (#123 step 6, ADR 0014), as
//! Moonraker and OctoPrint-Spoolman do, checked against `api/spoolman/spoolman.yaml`.

// These tests need only part of the shared service helper.
#[allow(dead_code)]
mod support;

use reqwest::Method;
use serde_json::Value;
use serde_json::json;
use support::BASIC_RED;
use support::Service;
use support::contract;
use support::service;

const PRINTER: &str = "192.168.1.42";
const LIST: &str = "/spool";
const ONE: &str = "/spool/{spool_id}";

/// The service with the printer's address on the allowlist.
async fn listed() -> Service {
    let service = service().await;
    let body = json!({ "network": PRINTER, "name": "Voron 2.4" });
    let (status, body) = service.post("/api/filament/spoolman/addresses", body).await;
    assert_eq!(status, 201, "{body}");
    service
}

/// A request to the Spoolman-compatible API at `path`, from the printer: its status, its
/// `x-total-count` when it has one, and its body.
async fn spoolman(service: &Service, path: &str) -> (u16, Option<String>, Value) {
    let response = reqwest::Client::new()
        .request(Method::GET, service.url(&format!("/spoolman/api/v1{path}")))
        .header("x-prism3d-client-address", PRINTER)
        .send()
        .await
        .expect("request");
    let status = response.status().as_u16();
    let count = response
        .headers()
        .get("x-total-count")
        .map(|value| value.to_str().expect("count").to_string());
    (status, count, response.json().await.expect("json"))
}

/// The spools listed, checked against the contract, with their count.
async fn list(service: &Service, query: &str) -> Vec<Value> {
    let (status, count, body) = spoolman(service, &format!("{LIST}{query}")).await;
    contract::check_spoolman("get", LIST, status, &body);
    assert_eq!(status, 200, "{body}");
    let spools = body.as_array().expect("spools").clone();
    assert_eq!(count, Some(spools.len().to_string()));
    spools
}

/// Spool `id`, checked against the contract, with its status.
async fn one(service: &Service, id: &str) -> (u16, Value) {
    let (status, _, body) = spoolman(service, &format!("/spool/{id}")).await;
    contract::check_spoolman("get", ONE, status, &body);
    (status, body)
}

/// A full 1000 g spool of Basic Red on its own 250 g spool.
async fn red(service: &Service) -> String {
    service
        .add(json!({
            "color_id": BASIC_RED,
            "starting_weight_grams": 1000,
            "bought_as": "spool",
            "empty_spool_weight_grams": 250,
        }))
        .await
}

async fn sql(service: &Service, statement: &'static str, code: &str) {
    sqlx::query(statement)
        .bind(code)
        .execute(&service.pool)
        .await
        .expect(statement);
}

fn ids(spools: &[Value]) -> Vec<i64> {
    spools
        .iter()
        .map(|spool| spool["id"].as_i64().expect("id"))
        .collect()
}

#[tokio::test]
async fn a_spool_reads_as_spoolman_shows_one() {
    let service = listed().await;
    let code = red(&service).await;

    let spools = list(&service, "").await;
    assert_eq!(ids(&spools), [1]);
    let (status, spool) = one(&service, "1").await;
    assert_eq!(status, 200, "{spool}");
    assert_eq!(spools[0], spool);

    assert_eq!(spool["remaining_weight"], 1000.0);
    assert_eq!(spool["initial_weight"], 1000.0);
    assert_eq!(spool["used_weight"], 0.0);
    assert_eq!(spool["spool_weight"], 250.0);
    assert_eq!(spool["archived"], false);
    assert_eq!(spool["extra"]["code"], format!("\"{code}\""));
    assert!(spool.get("first_used").is_none(), "{spool}");
    // 1000 g of PLA at 1.26 g/cm³ and 1.75 mm is about 330 m.
    let length = spool["remaining_length"].as_f64().expect("length");
    assert!((length - 330_000.0).abs() < 1_000.0, "{length}");

    let filament = &spool["filament"];
    assert_eq!(filament["density"], 1.26);
    assert_eq!(filament["diameter"], 1.75);
    assert_eq!(filament["material"], "PLA");
    assert_eq!(filament["color_hex"], "C12E1F");
    assert_eq!(filament["vendor"]["name"], "Bambu Lab");
}

#[tokio::test]
async fn spools_of_one_filament_share_its_numbers_until_one_is_edited() {
    let service = listed().await;
    let first = red(&service).await;
    red(&service).await;
    let spools = list(&service, "").await;
    let numbers = |spool: &Value| {
        (
            spool["filament"]["id"].clone(),
            spool["filament"]["vendor"]["id"].clone(),
        )
    };
    assert_eq!(numbers(&spools[0]), numbers(&spools[1]));

    sql(
        &service,
        "update spools set details_edited = '{\"filament.density\": 1.3}' where code = $1",
        &first,
    )
    .await;
    let edited = list(&service, "").await;
    assert_eq!(edited[0]["filament"]["density"], 1.3);
    assert_ne!(edited[0]["filament"]["id"], spools[0]["filament"]["id"]);
    assert_eq!(
        edited[0]["filament"]["vendor"]["id"],
        spools[0]["filament"]["vendor"]["id"]
    );
    assert_eq!(numbers(&edited[1]), numbers(&spools[1]));
    // Numbers stay put once given.
    assert_eq!(list(&service, "").await, edited);
}

#[tokio::test]
async fn a_used_up_spool_is_listed_only_when_asked_and_a_removed_one_only_by_its_id() {
    let service = listed().await;
    red(&service).await;
    let used_up = red(&service).await;
    let removed = red(&service).await;
    sql(
        &service,
        "update spools set remaining_weight_grams = 0, archived_at = now() where code = $1",
        &used_up,
    )
    .await;
    sql(
        &service,
        "update spools set remaining_weight_grams = 0, archived_at = now(), \
         removed_at = now() where code = $1",
        &removed,
    )
    .await;

    assert_eq!(ids(&list(&service, "").await), [1]);
    assert_eq!(ids(&list(&service, "?allow_archived=True").await), [1, 2]);
    assert_eq!(ids(&list(&service, "?allow_archived=false").await), [1]);
    let (status, spool) = one(&service, "3").await;
    assert_eq!(status, 200, "{spool}");
    assert_eq!(spool["archived"], true);
}

#[tokio::test]
async fn a_spool_without_a_usable_density_or_any_values_is_left_out_and_says_why() {
    let service = listed().await;
    red(&service).await;
    let unknown = red(&service).await;
    sql(
        &service,
        "update spools set details = jsonb_set(details, '{filament,density}', 'null') \
         where code = $1",
        &unknown,
    )
    .await;

    let zero = red(&service).await;
    sql(
        &service,
        "update spools set details = jsonb_set(details, '{filament,density}', '0') \
         where code = $1",
        &zero,
    )
    .await;
    let uncopied = red(&service).await;
    sql(
        &service,
        "update spools set details = null where code = $1",
        &uncopied,
    )
    .await;

    assert_eq!(ids(&list(&service, "").await), [1]);
    for id in ["2", "3"] {
        let (status, body) = one(&service, id).await;
        assert_eq!(status, 404);
        assert_eq!(
            body["message"],
            format!(
                "Spool {id}'s diameter or density is not known, so it can't be shown as a \
                 Spoolman spool. Add them to the spool in Prism3D."
            )
        );
    }
    let (status, body) = one(&service, "4").await;
    assert_eq!(status, 404);
    assert_eq!(
        body["message"],
        "Spool 4 has no filament values, so it can't be shown as a Spoolman spool. Choose its \
         color or enter its values in Prism3D."
    );
}

#[tokio::test]
async fn bad_input_and_unknown_spools_are_refused_as_spoolman_refuses_them() {
    let service = listed().await;
    red(&service).await;

    let (status, body) = one(&service, "57").await;
    assert_eq!(status, 404);
    assert_eq!(body, json!({ "message": "No spool with ID 57 found." }));

    let (status, body) = one(&service, "first").await;
    assert_eq!(status, 422);
    assert_eq!(body["detail"][0]["loc"], json!(["path", "spool_id"]));
    assert_eq!(body["detail"][0]["type"], "int_parsing");
    assert_eq!(body["detail"][0]["input"], "first");

    let (status, _, body) = spoolman(&service, "/spool?allow_archived=maybe").await;
    contract::check_spoolman("get", LIST, status, &body);
    assert_eq!(status, 422);
    assert_eq!(body["detail"][0]["loc"], json!(["query", "allow_archived"]));
    assert_eq!(body["detail"][0]["type"], "bool_parsing");
}

#[tokio::test]
async fn a_method_not_served_on_a_spool_route_answers_as_an_unserved_route() {
    let service = listed().await;
    red(&service).await;
    let client = reqwest::Client::new();
    for (method, path) in [
        (Method::PUT, "/spool"),
        (Method::POST, "/spool/1"),
        (Method::GET, "/spool/1/use"),
        (Method::GET, "/backup"),
    ] {
        let response = client
            .request(method, service.url(&format!("/spoolman/api/v1{path}")))
            .header("x-prism3d-client-address", PRINTER)
            .send()
            .await
            .expect("request");
        assert_eq!(response.status().as_u16(), 404, "{path}");
        let body: Value = response.json().await.expect("json");
        assert_eq!(
            body,
            json!({ "message": "Prism3D does not serve this Spoolman route." })
        );
    }
}
