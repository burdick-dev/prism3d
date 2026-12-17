//! A registered client of the public API (ADR 0021) and its requests, each answer checked against
//! the contract by [`super::contract`].

use serde_json::Value;
use serde_json::json;

use super::Service;
use super::contract;

pub const PREFIX: &str = "/api/filament/v1";
const PROFILE: &str = "d4464fe5-f670-41c5-a3a0-becd71e938ff";

pub struct Client {
    pub id: String,
    pub token: String,
}

/// Registers a client with `scopes`, as a signed-in person does in Settings, and gets it a token.
pub async fn client(service: &Service, scopes: &[&str]) -> Client {
    let registered: Value = reqwest::Client::new()
        .post(service.url("/api/filament/clients"))
        .header("x-prism3d-profile", PROFILE)
        .json(&json!({ "name": format!("Client {}", uuid::Uuid::new_v4()), "scopes": scopes }))
        .send()
        .await
        .expect("register")
        .json()
        .await
        .expect("registered");
    let id = registered["id"].as_str().expect("id").to_string();
    let form = [
        ("grant_type", "client_credentials"),
        ("client_id", id.as_str()),
        (
            "client_secret",
            registered["secret"].as_str().expect("secret"),
        ),
    ];
    let token: Value = reqwest::Client::new()
        .post(service.url(&format!("{PREFIX}/token")))
        .form(&form)
        .send()
        .await
        .expect("token request")
        .json()
        .await
        .expect("token");
    let token = token["access_token"]
        .as_str()
        .expect("access token")
        .to_string();
    Client { id, token }
}

/// Revokes the client, as its person does in Settings.
pub async fn revoke(service: &Service, client: &Client) {
    let response = reqwest::Client::new()
        .delete(service.url(&format!("/api/filament/clients/{}", client.id)))
        .header("x-prism3d-profile", PROFILE)
        .send()
        .await
        .expect("revoke");
    assert_eq!(response.status().as_u16(), 204);
}

/// `GET` of `path` under the API with `token`, checked as an answer of the operation at
/// `template`. Answers the status and the body.
pub async fn get(
    service: &Service,
    token: Option<&str>,
    template: &str,
    path: &str,
) -> (u16, Value) {
    let mut request = reqwest::Client::new().get(service.url(&format!("{PREFIX}{path}")));
    if let Some(token) = token {
        request = request.bearer_auth(token);
    }
    let response = request.send().await.expect("request");
    let status = response.status().as_u16();
    let content_type = response
        .headers()
        .get("content-type")
        .map(|value| value.to_str().expect("content type").to_string())
        .unwrap_or_default();
    let body: Value = response.json().await.expect("a JSON answer");
    contract::check("get", template, status, &content_type, &body);
    (status, body)
}
