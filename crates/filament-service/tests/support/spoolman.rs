//! A caller of the Spoolman-compatible API (ADR 0014) on the allowlist, and its requests, each
//! answer checked against `api/spoolman/spoolman.yaml` by [`super::contract`].

use reqwest::Method;
use serde_json::Value;
use serde_json::json;

use super::BASIC_RED;
use super::Service;
use super::contract;
use super::public;

/// The printer's address, on the allowlist.
pub const PRINTER: &str = "192.168.1.42";

/// The service with the printer's address on the allowlist.
pub async fn listed() -> Service {
    let service = super::service().await;
    let body = json!({ "network": PRINTER, "name": "Voron 2.4" });
    let (status, body) = service.post("/api/filament/spoolman/addresses", body).await;
    assert_eq!(status, 201, "{body}");
    service
}

/// A full 1000 g spool of Basic Red on its own 250 g spool, bought for 24.99 USD.
pub async fn red(service: &Service) -> String {
    service
        .add(json!({
            "color_id": BASIC_RED,
            "starting_weight_grams": 1000,
            "bought_as": "spool",
            "empty_spool_weight_grams": 250,
            "price": 24.99,
            "currency": "USD",
        }))
        .await
}

/// A shelf named `name`, answering its code.
pub async fn shelf(service: &Service, name: &str) -> String {
    let form = json!({ "name": name, "kind": "shelf" });
    let (status, body) = service.post("/api/filament/places", form).await;
    assert_eq!(status, 201, "{body}");
    body["code"].as_str().expect("code").to_string()
}

/// The spool `code`'s number, its Spoolman id.
pub async fn number(service: &Service, code: &str) -> i64 {
    sqlx::query_scalar("select number from spools where code = $1")
        .bind(code)
        .fetch_one(&service.pool)
        .await
        .expect("number")
}

/// The path template in the contract that names `path`, such as `/setting/{key}` for
/// `/setting/currency`.
pub fn template(path: &str) -> String {
    let document = contract::read("api/spoolman/spoolman.yaml");
    let path = path.split('?').next().unwrap_or_default();
    let parts: Vec<&str> = path.split('/').collect();
    let named = |template: &&String| {
        let pieces: Vec<&str> = template.split('/').collect();
        pieces.len() == parts.len()
            && pieces
                .iter()
                .zip(&parts)
                .all(|(piece, part)| piece == part || piece.starts_with('{'))
    };
    let templates: Vec<String> = document["paths"]
        .as_object()
        .expect("paths")
        .keys()
        .cloned()
        .collect();
    templates
        .iter()
        .find(|template| *template == path)
        .or_else(|| templates.iter().find(named))
        .unwrap_or_else(|| panic!("the contract serves no {path}"))
        .clone()
}

/// `method` of `path` under `/spoolman/api/v1` from the printer, with `body` sent as it is,
/// checked against the contract: its status and its body, `null` for none.
pub async fn send(
    service: &Service,
    method: Method,
    path: &str,
    body: Option<&str>,
) -> (u16, Value) {
    let mut request = reqwest::Client::new()
        .request(
            method.clone(),
            service.url(&format!("/spoolman/api/v1{path}")),
        )
        .header("x-prism3d-client-address", PRINTER);
    if let Some(body) = body {
        request = request
            .header("content-type", "application/json")
            .body(body.to_string());
    }
    let response = request.send().await.expect("request");
    let status = response.status().as_u16();
    let text = response.text().await.expect("body");
    let body: Value = if text.is_empty() {
        Value::Null
    } else {
        serde_json::from_str(&text).expect("json")
    };
    let method = method.as_str().to_lowercase();
    contract::check_spoolman(&method, &template(path), status, &body);
    (status, body)
}

/// As [`send`], with a JSON body.
pub async fn call(service: &Service, method: Method, path: &str, body: Value) -> (u16, Value) {
    send(service, method, path, Some(&body.to_string())).await
}

/// `GET` of `path`, as [`send`].
pub async fn get(service: &Service, path: &str) -> (u16, Value) {
    send(service, Method::GET, path, None).await
}

/// The spool `code` as the public API reads it.
pub async fn public_spool(service: &Service, code: &str) -> Value {
    let reader = public::client(service, &["spools:read"]).await;
    let path = format!("/spools/{code}");
    let (status, body) = public::get(service, Some(&reader.token), "/spools/{code}", &path).await;
    assert_eq!(status, 200, "{body}");
    body
}

/// What the public API says is left on the spool `code`, in grams.
pub async fn remaining(service: &Service, code: &str) -> f64 {
    let spool = public_spool(service, code).await;
    spool["amount"]["remaining"]["value"]
        .as_f64()
        .expect("remaining")
}
