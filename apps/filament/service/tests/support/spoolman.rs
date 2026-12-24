//! A caller of the Spoolman-compatible API (ADR 0014) on the allowlist, and its requests, each
//! answer checked against `api/spoolman/spoolman.yaml` by [`super::contract`].

use chrono::{DateTime, Utc};
use filament_service::Database;
use reqwest::{Method, Response, StatusCode, header::CONTENT_TYPE};
use serde_json::Value;
use serde_json::json;

use super::BASIC_RED;
use super::Service;
use super::contract;
use super::public;

/// The printer's address, on the allowlist.
pub const PRINTER: &str = "192.168.1.42";

const CLOSED_AT: DateTime<Utc> = DateTime::<Utc>::UNIX_EPOCH;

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
    crate::owner_sql!(
        &service.pool,
        sqlx::query_scalar("select number from spools where code = $1").bind(code),
        fetch_one
    )
    .expect("number")
}

/// Sets a spool's copied density to a known number or JSON null.
pub async fn set_copied_density(service: &Service, code: &str, density: Option<f64>) {
    let statement = match &service.pool {
        Database::Postgres(_) => {
            "update spools set details = jsonb_set(details, '{filament,density}', $2) where code = $1"
        }
        Database::Sqlite(_) => {
            "update spools set details = json_set(details, '$.filament.density', json($2)) where code = $1"
        }
    };
    crate::owner_sql!(
        &service.pool,
        sqlx::query(statement).bind(code).bind(json!(density)),
        execute
    )
    .expect("set copied density");
}

/// Gives an otherwise unedited spool an overridden density.
pub async fn edit_density(service: &Service, code: &str) {
    crate::owner_sql!(
        &service.pool,
        sqlx::query(
            "update spools set details_edited = '{\"filament.density\": 1.3}' where code = $1"
        )
        .bind(code),
        execute
    )
    .expect("override the density");
}

/// Puts a spool in the archived state with no remaining weight.
pub async fn archive(service: &Service, code: &str) {
    crate::owner_sql!(
        &service.pool,
        |time| sqlx::query(
            "update spools set remaining_weight_grams = 0, archived_at = $2 where code = $1",
        )
        .bind(code)
        .bind(time(CLOSED_AT)),
        execute
    )
    .expect("archive the spool");
}

/// Puts a spool in the removed state with no remaining weight.
pub async fn remove(service: &Service, code: &str) {
    crate::owner_sql!(
        &service.pool,
        |time| sqlx::query(
            "update spools set remaining_weight_grams = 0, archived_at = $2, removed_at = $2 \
             where code = $1",
        )
        .bind(code)
        .bind(time(CLOSED_AT)),
        execute
    )
    .expect("remove the spool");
}

/// The path template in the contract that names `path`, such as `/setting/{key}` for
/// `/setting/currency`.
fn template(path: &str) -> &'static str {
    let document = contract::spoolman();
    let path = path.split('?').next().unwrap_or_default();
    let parts: Vec<&str> = path.split('/').collect();
    let named = |template: &&String| {
        let pieces: Vec<&str> = template.split('/').collect();
        pieces.len() == parts.len()
            && pieces
                .iter()
                .zip(&parts)
                .all(|(piece, part)| piece == part || (piece.starts_with('{') && !part.is_empty()))
    };
    let paths = document["paths"].as_object().expect("paths");
    paths
        .get_key_value(path)
        .map(|(name, _)| name)
        .or_else(|| paths.keys().find(named))
        .unwrap_or_else(|| panic!("the contract serves no {path}"))
}

/// Read and check the real response's HTTP status, media type and body against the contract.
pub async fn answer(response: Response, method: &Method, path: &str) -> (u16, Value) {
    let status = response.status();
    let content_type = response.headers().get(CONTENT_TYPE).cloned();
    let content_type = content_type
        .as_ref()
        .map_or("", |header| header.to_str().expect("content type"));
    let bytes = response.bytes().await.expect("response body");
    let body = if status == StatusCode::NO_CONTENT {
        assert!(bytes.is_empty(), "{method} {path} answered 204 with a body");
        Value::Null
    } else {
        serde_json::from_slice(&bytes).expect("JSON response")
    };
    contract::check_spoolman(
        &method.as_str().to_ascii_lowercase(),
        template(path),
        status.as_u16(),
        content_type,
        &body,
    );
    (status.as_u16(), body)
}

/// Sends without checking a request body, so deliberately malformed inputs reach the service.
/// The real answer is still checked against the contract.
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
            .header(CONTENT_TYPE, "application/json")
            .body(body.to_string());
    }
    let response = request.send().await.expect("request");
    answer(response, &method, path).await
}

/// Sends a JSON body the contract accepts and checks the service's response.
pub async fn call(service: &Service, method: Method, path: &str, body: Value) -> (u16, Value) {
    contract::check_spoolman_request(&method.as_str().to_ascii_lowercase(), template(path), &body);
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
