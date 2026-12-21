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
        .header("x-prism3d-role", "admin")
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
        .header("x-prism3d-role", "admin")
        .header("x-prism3d-profile", PROFILE)
        .send()
        .await
        .expect("revoke");
    assert_eq!(response.status().as_u16(), 204);
}

/// An answer: its status, its headers and its body, `null` for none. A file, such as a label, is
/// its bytes, and its body is their text.
pub struct Answer {
    pub status: u16,
    pub headers: reqwest::header::HeaderMap,
    pub body: Value,
    pub bytes: Vec<u8>,
}

impl Answer {
    /// The answer's header `name`, or `""` without one.
    pub fn header(&self, name: &str) -> &str {
        self.headers
            .get(name)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
    }
}

/// The body of an answer of `content_type`: JSON read, a file as its text, `null` for none.
fn body_of(content_type: &str, bytes: &[u8]) -> Value {
    if bytes.is_empty() {
        return Value::Null;
    }
    if content_type.contains("json") {
        return serde_json::from_slice(bytes)
            .unwrap_or_else(|error| panic!("{error}: {}", String::from_utf8_lossy(bytes)));
    }
    Value::String(String::from_utf8_lossy(bytes).into_owned())
}

/// Reads `response` and checks it as an answer of `method` at `template`.
async fn answer(response: reqwest::Response, method: &str, template: &str) -> Answer {
    let status = response.status().as_u16();
    let headers = response.headers().clone();
    let bytes = response
        .bytes()
        .await
        .map(|bytes| bytes.to_vec())
        .unwrap_or_default();
    let content_type = headers
        .get("content-type")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_string();
    let body = body_of(&content_type, &bytes);
    contract::check(method, template, status, &content_type, &body);
    Answer {
        status,
        headers,
        body,
        bytes,
    }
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
    let answer = answer(response, "get", template).await;
    (answer.status, answer.body)
}

/// A call of the operation at `template`, such as `/spools/{code}`, for [`call`].
pub struct Call<'a> {
    pub method: reqwest::Method,
    pub template: &'a str,
    pub path: String,
    /// The body, and whether it is checked against the contract before it is sent: a body sent on
    /// purpose to be refused is not.
    pub body: Option<(Value, bool)>,
    /// The `ETag` an edit names in `If-Match`.
    pub if_match: Option<String>,
}

impl<'a> Call<'a> {
    pub fn new(method: reqwest::Method, template: &'a str, path: &str) -> Self {
        Self {
            method,
            template,
            path: path.to_string(),
            body: None,
            if_match: None,
        }
    }

    pub fn body(self, body: Value) -> Self {
        Self {
            body: Some((body, true)),
            ..self
        }
    }

    pub fn wrong_body(self, body: Value) -> Self {
        Self {
            body: Some((body, false)),
            ..self
        }
    }

    pub fn if_match(self, etag: &str) -> Self {
        Self {
            if_match: Some(etag.to_string()),
            ..self
        }
    }
}

/// Makes `call` under the API with `token`: its body checked against the operation's request, and
/// the answer against its responses.
pub async fn call(service: &Service, token: &str, call: Call<'_>) -> Answer {
    let name = call.method.as_str().to_ascii_lowercase();
    let mut request = reqwest::Client::new()
        .request(
            call.method.clone(),
            service.url(&format!("{PREFIX}{}", call.path)),
        )
        .bearer_auth(token);
    if let Some((body, checked)) = &call.body {
        if *checked {
            contract::check_request(&name, call.template, body);
        }
        request = request
            .header("content-type", media(&call.method))
            .body(body.to_string());
    }
    let request = call
        .if_match
        .iter()
        .fold(request, |request, etag| request.header("if-match", etag));
    let response = request.send().await.expect("request");
    answer(response, &name, call.template).await
}

/// The type of a request's body: an edit sends a JSON Merge Patch.
fn media(method: &reqwest::Method) -> &'static str {
    if method == reqwest::Method::PATCH {
        "application/merge-patch+json"
    } else {
        "application/json"
    }
}

/// `method` of `path` under the API with `token` and `body`, checked as a call of the operation at
/// `template`: the body against its request, when `checked`, and the answer against its
/// responses. Answers the status and the body, `null` for none.
pub async fn send(
    service: &Service,
    token: &str,
    method: reqwest::Method,
    (template, path): (&str, &str),
    body: Option<(Value, bool)>,
) -> (u16, Value) {
    let mut request = Call::new(method, template, path);
    request.body = body;
    let answer = call(service, token, request).await;
    (answer.status, answer.body)
}
