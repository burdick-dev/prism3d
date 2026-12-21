//! Loopback registration, token exchange and the read-only Prusa identity tool.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::{Form, Json, Router};
use serde_json::{Value, json};
use tokio::sync::Notify;

#[path = "tls.rs"]
mod tls;

pub const CLIENT: &str = "fixture+app";
pub const PRIVATE: &str = "fixture-private-";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Calls {
    pub registrations: usize,
    pub exchanges: Vec<String>,
    pub renewals: Vec<String>,
    pub methods: Vec<String>,
    pub verified: Vec<String>,
    pub listed: Vec<String>,
    pub details: Vec<Value>,
}

#[derive(Clone, Default)]
pub struct Prusa {
    calls: Arc<Mutex<Calls>>,
    failure: Arc<Mutex<Option<StatusCode>>>,
    printers: Arc<Mutex<Option<Value>>>,
    detail: Arc<Mutex<HashMap<String, Value>>>,
    detail_failure: Arc<Mutex<Option<StatusCode>>>,
    list_failure: Arc<Mutex<Option<StatusCode>>>,
    subject_override: Arc<Mutex<Option<String>>>,
    hold_printers: Arc<AtomicBool>,
    hold_detail: Arc<AtomicBool>,
    pub waiting: Arc<Notify>,
    pub resume: Arc<Notify>,
}

impl Prusa {
    pub async fn serve(&self) -> prism3d::prusa::Connector {
        let (address, certificate) = self.listen().await;
        prism3d::prusa::Connector::loopback(address, certificate)
    }

    pub async fn listen(&self) -> (std::net::SocketAddr, reqwest::Certificate) {
        let router = Router::new()
            .route("/register", post(register))
            .route("/token", post(token))
            .route("/mcp", post(mcp))
            .with_state(self.clone());
        tls::serve(router).await
    }

    pub fn calls(&self) -> Calls {
        self.calls.lock().unwrap().clone()
    }

    pub fn fail_next_check(&self, status: StatusCode) {
        *self.failure.lock().unwrap() = Some(status);
    }

    pub fn offer_printers(&self, result: Value) {
        *self.printers.lock().unwrap() = Some(result);
    }

    pub fn reject_listing(&self, status: StatusCode) {
        *self.list_failure.lock().unwrap() = Some(status);
    }

    pub fn detail(&self, id: &str, data: Value) {
        self.detail.lock().unwrap().insert(id.into(), data);
    }

    pub fn reject_detail(&self, status: StatusCode) {
        *self.detail_failure.lock().unwrap() = Some(status);
    }

    pub fn change_identity(&self, id: &str) {
        *self.subject_override.lock().unwrap() = Some(id.to_owned());
    }

    pub fn pause_next_listing(&self) {
        self.hold_printers.store(true, Ordering::Release);
    }

    pub fn pause_next_detail(&self) {
        self.hold_detail.store(true, Ordering::Release);
    }

    async fn pause_if_requested(&self, hold: &AtomicBool) {
        if hold.swap(false, Ordering::Acquire) {
            self.waiting.notify_one();
            self.resume.notified().await;
        }
    }
}

async fn register(State(prusa): State<Prusa>, Json(mut app): Json<Value>) -> impl IntoResponse {
    prusa.calls.lock().unwrap().registrations += 1;
    assert_eq!(app["scope"], "basic_info openid");
    app["client_id"] = json!(CLIENT);
    (StatusCode::CREATED, Json(app))
}

async fn token(
    State(prusa): State<Prusa>,
    Form(form): Form<HashMap<String, String>>,
) -> Json<Value> {
    if form["grant_type"] == "refresh_token" {
        let token = &form["refresh_token"];
        prusa.calls.lock().unwrap().renewals.push(token.clone());
        let refresh = token.strip_prefix(PRIVATE).unwrap();
        let code = refresh
            .strip_prefix("refresh-")
            .or_else(|| refresh.strip_prefix("rotated-"))
            .unwrap();
        return Json(json!({
            "token_type":"Bearer", "access_token":format!("{PRIVATE}renewed-{code}"),
            "refresh_token":format!("{PRIVATE}rotated-{code}"), "expires_in":3600,
        }));
    }
    let code = &form["code"];
    prusa.calls.lock().unwrap().exchanges.push(code.clone());
    if code == "hold-exchange" {
        prusa.waiting.notify_one();
        prusa.resume.notified().await;
    }
    assert_eq!(form["grant_type"], "authorization_code");
    assert_eq!(form["client_id"], CLIENT);
    assert!(!form["code_verifier"].is_empty());
    let mut reply = json!({
        "token_type": "Bearer",
        "access_token": format!("{PRIVATE}{code}"),
        "expires_in": 3600,
    });
    if code != "no-refresh" {
        reply["refresh_token"] = json!(format!("{PRIVATE}refresh-{code}"));
    }
    Json(reply)
}

async fn mcp(State(prusa): State<Prusa>, headers: HeaderMap, Json(body): Json<Value>) -> Response {
    let method = body["method"].as_str().unwrap();
    prusa.calls.lock().unwrap().methods.push(method.to_owned());
    if let Some(status) = prusa.failure.lock().unwrap().take() {
        return (status, fake_error()).into_response();
    }
    let result = match method {
        "initialize" => json!({"protocolVersion":"2025-11-25","capabilities":{"tools":{}}}),
        "notifications/initialized" => return StatusCode::ACCEPTED.into_response(),
        "tools/list" if prusa.printers.lock().unwrap().is_some() => {
            json!({"tools":[{"name":"auth_me"},{"name":"printer_list"},{"name":"printer_pause"},
            {"name":"printer_get","inputSchema":{"properties":{
                "printer_id":{"type":"string"},"organization_id":{"type":"integer"}
            }}}]})
        }
        "tools/list" => json!({"tools":[{"name":"auth_me"}]}),
        "tools/call" if body["params"]["name"] == "printer_list" => {
            assert_eq!(body["params"]["arguments"], json!({}));
            let bearer = headers["authorization"].to_str().unwrap();
            prusa.calls.lock().unwrap().listed.push(bearer.to_owned());
            if let Some(status) = prusa.list_failure.lock().unwrap().take() {
                return (status, fake_error()).into_response();
            }
            prusa.pause_if_requested(&prusa.hold_printers).await;
            prusa
                .printers
                .lock()
                .unwrap()
                .clone()
                .expect("not advertised")
        }
        "tools/call" if body["params"]["name"] == "printer_get" => {
            let args = &body["params"]["arguments"];
            prusa.calls.lock().unwrap().details.push(args.clone());
            if let Some(status) = prusa.detail_failure.lock().unwrap().take() {
                return (status, fake_error()).into_response();
            }
            let key = args["printer_id"].as_str().unwrap();
            let result = match prusa.detail.lock().unwrap().get(key) {
                Some(value) => json!({"structuredContent":value}),
                None => json!({"isError":true}),
            };
            prusa.pause_if_requested(&prusa.hold_detail).await;
            result
        }
        "tools/call" => {
            assert_eq!(body["params"]["name"], "auth_me");
            identity(&prusa, headers["authorization"].to_str().unwrap())
        }
        _ => panic!("unexpected MCP method: {method}"),
    };
    Json(json!({"jsonrpc":"2.0", "id":body["id"], "result":result})).into_response()
}

fn identity(prusa: &Prusa, bearer: &str) -> Value {
    prusa.calls.lock().unwrap().verified.push(bearer.to_owned());
    let token = bearer
        .strip_prefix("Bearer ")
        .unwrap()
        .strip_prefix(PRIVATE)
        .unwrap();
    let code = token.strip_prefix("renewed-").unwrap_or(token);
    // Different codes for the same account use a dotted suffix.
    let subject = prusa
        .subject_override
        .lock()
        .unwrap()
        .clone()
        .unwrap_or_else(|| code.split('.').next().unwrap().to_owned());
    json!({"structuredContent":{
        "id":format!("{PRIVATE}id-{subject}"),
        "email":format!("{PRIVATE}{code}@example.com"),
        "full_name":format!("{PRIVATE}Member {code}")
    }})
}

fn fake_error() -> String {
    format!("{PRIVATE}provider-detail")
}
