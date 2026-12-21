use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::post;
use axum::{Form, Json, Router};
use serde_json::{Value, json};
use uuid::Uuid;

use super::{Connector, Failure, Grant, ISSUER, MAX_REPLY, RESOURCE, Registration};

mod discovery;
#[path = "../../tests/prusa_accounts/tls.rs"]
pub(super) mod tls;

type Fields = HashMap<String, String>;
const ORIGIN: &str = "https://workshop.example";
const CALLBACK: &str = "https://workshop.example/api/connected-accounts/prusa/callback";

async fn fixture(router: Router) -> Connector {
    let (address, certificate) = tls::serve(router).await;
    Connector::loopback(address, certificate)
}

async fn register(Json(mut app): Json<Value>) -> impl IntoResponse {
    assert_eq!(app["redirect_uris"], json!([CALLBACK]));
    assert_eq!(
        app["grant_types"],
        json!(["authorization_code", "refresh_token"])
    );
    assert_eq!(app["response_types"], json!(["code"]));
    assert_eq!(app["token_endpoint_auth_method"], "none");
    assert_eq!(app["scope"], "basic_info openid");
    app["client_id"] = json!("fixture+app");
    (StatusCode::CREATED, Json(app))
}

async fn registration(router: Router) -> Registration {
    let connector = fixture(router.route("/register", post(register))).await;
    Registration::register_at(ORIGIN, &connector).await.unwrap()
}

fn issued(access: &str) -> Value {
    json!({"token_type":"Bearer", "access_token":access, "expires_in":3600})
}

async fn finish(app: &Registration, profile: Uuid) -> Result<Grant, Failure> {
    let (_, attempt) = app.begin(profile);
    let state = attempt.state.clone();
    attempt.finish(profile, &state, ISSUER, "once+&only").await
}

#[tokio::test]
async fn requests_are_pinned_to_the_https_issuer_and_expected_paths() {
    let (address, certificate) = tls::serve(Router::new()).await;
    let local = Connector::loopback(address, certificate);
    for (connector, expected) in [
        (Connector::default(), "https://mcp.prusa3d.com/".to_owned()),
        (local, format!("https://{address}/")),
    ] {
        let transport = connector.transport().unwrap();
        assert_eq!(transport.issuer(), expected);
        for (request, path) in [
            (transport.register(), "register"),
            (transport.token(), "token"),
            (transport.mcp(), "mcp"),
        ] {
            let request = request.build().unwrap();
            assert_eq!(request.method(), reqwest::Method::POST);
            assert_eq!(request.url().as_str(), format!("{expected}{path}"));
        }
    }
}

#[tokio::test]
async fn loopback_rejects_a_certificate_from_another_fixture() {
    let (address, certificate) = tls::serve(Router::new().route("/register", post(register))).await;
    let (_, unrelated) = tls::serve(Router::new()).await;
    let wrong = Connector::loopback(address, unrelated);
    assert!(matches!(
        Registration::register_at(ORIGIN, &wrong).await,
        Err(Failure::Unavailable)
    ));
    let pinned = Connector::loopback(address, certificate);
    Registration::register_at(ORIGIN, &pinned).await.unwrap();
}

#[tokio::test]
async fn authorization_and_exchange_bind_the_code_to_this_profile_and_mcp_resource() {
    let challenge = Arc::new(Mutex::new(String::new()));
    let expected = challenge.clone();
    let exchange = move |headers: HeaderMap, Form(form): Form<Fields>| async move {
        use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
        use sha2::{Digest, Sha256};

        assert!(!headers.contains_key("authorization"));
        assert_eq!(form.len(), 6);
        assert_eq!(form["resource"], RESOURCE);
        assert_eq!(form["redirect_uri"], CALLBACK);
        assert_eq!(form["client_id"], "fixture+app");
        assert_eq!(form["grant_type"], "authorization_code");
        assert_eq!(form["code"], "once+&only");
        let hash = Sha256::digest(form["code_verifier"].as_bytes());
        assert_eq!(URL_SAFE_NO_PAD.encode(hash), *expected.lock().unwrap());
        Json(issued("first"))
    };
    let app = registration(Router::new().route("/token", post(exchange))).await;
    let profile = Uuid::new_v4();
    let (url, pending) = app.begin(profile);
    assert_eq!(
        url.origin().ascii_serialization(),
        "https://mcp.prusa3d.com"
    );
    assert_eq!(url.path(), "/authorize");
    let query: Fields = url.query_pairs().into_owned().collect();
    assert_eq!(query.len(), 8);
    assert_eq!(query["client_id"], "fixture+app");
    assert_eq!(query["response_type"], "code");
    assert_eq!(query["resource"], RESOURCE);
    assert_eq!(query["scope"], "basic_info openid");
    assert_eq!(query["redirect_uri"], CALLBACK);
    assert_eq!(query["code_challenge_method"], "S256");
    assert_ne!(query["code_challenge"], pending.verifier);
    *challenge.lock().unwrap() = query["code_challenge"].clone();
    let (_, other) = app.begin(profile);
    assert_ne!(other.state, query["state"]);
    assert_ne!(other.verifier, pending.verifier);
    let mut grant = pending
        .finish(profile, &query["state"], ISSUER, "once+&only")
        .await
        .unwrap();
    assert_eq!(grant.ensure_current().await, Ok(false));
    grant.tokens.expires = std::time::SystemTime::now();
    assert_eq!(grant.ensure_current().await, Err(Failure::Reconnect));
}

#[tokio::test]
async fn mismatched_or_expired_callbacks_never_exchange_a_code() {
    let app = registration(Router::new()).await;
    let profile = Uuid::new_v4();
    for (owner, issuer, code, valid_state) in [
        (Uuid::new_v4(), ISSUER, "code", true),
        (profile, "https://elsewhere.example/", "code", true),
        (profile, ISSUER, "code", false),
        (profile, ISSUER, "", true),
        (profile, ISSUER, "code\n", true),
    ] {
        let (_, attempt) = app.begin(profile);
        let state = attempt.state.clone();
        let result = attempt
            .finish(
                owner,
                if valid_state { &state } else { "wrong" },
                issuer,
                code,
            )
            .await;
        assert!(matches!(result, Err(Failure::InvalidCallback)));
    }
    let (_, attempt) = app.begin(profile);
    let state = attempt.state.clone();
    tokio::time::pause();
    tokio::time::advance(super::ATTEMPT_LIFETIME).await;
    assert!(matches!(
        attempt.finish(profile, &state, ISSUER, "code").await,
        Err(Failure::InvalidCallback)
    ));
}

#[tokio::test]
async fn registration_rejects_other_callbacks_secrets_and_untrusted_origins() {
    let connector = fixture(Router::new()).await;
    for origin in [
        "http://workshop.example",
        "https://user@host",
        "https://host/path",
    ] {
        assert!(matches!(
            Registration::register_at(origin, &connector).await,
            Err(Failure::InvalidOrigin)
        ));
    }
    for (field, value) in [
        ("redirect_uris", json!(["https://wrong.example"])),
        ("token_endpoint_auth_method", json!("client_secret_basic")),
        ("client_secret", json!("unexpected")),
        ("client_id", json!("")),
    ] {
        let handler = move |Json(mut app): Json<Value>| async move {
            app["client_id"] = json!("fixture");
            app[field] = value;
            Json(app)
        };
        let connector = fixture(Router::new().route("/register", post(handler))).await;
        assert!(matches!(
            Registration::register_at(ORIGIN, &connector).await,
            Err(Failure::Registration)
        ));
    }
}

async fn identity_server(headers: HeaderMap, Json(body): Json<Value>) -> Response {
    assert_eq!(headers["accept"], "application/json, text/event-stream");
    assert_eq!(headers["authorization"], "Bearer current");
    assert_eq!(body["jsonrpc"], "2.0");
    let version = "2025-11-25";
    if body["method"] == "initialize" {
        assert_eq!(body["params"]["protocolVersion"], version);
        assert!(!headers.contains_key("mcp-session-id"));
        return ([("mcp-session-id", "session")], Json(json!({
            "jsonrpc":"2.0", "id":1, "result":{"protocolVersion":version, "capabilities":{"tools":{}}}
        }))).into_response();
    }
    assert_eq!(headers["mcp-session-id"], "session");
    assert_eq!(headers["mcp-protocol-version"], version);
    if body["method"] == "notifications/initialized" {
        assert!(body.get("id").is_none());
        return StatusCode::ACCEPTED.into_response();
    }
    if body["method"] == "tools/call" {
        assert_eq!(body["id"], 4);
        assert_eq!(body["params"], json!({"name":"auth_me","arguments":{}}));
        return Json(json!({"jsonrpc":"2.0","id":4,"result":{
            "structuredContent":{"id":"fixture-account"}
        }}))
        .into_response();
    }
    assert_eq!(body["method"], "tools/list");
    if body["id"] == 2 {
        let event = concat!(
            ": comment\r\n\r\ndata: {\"jsonrpc\":\"2.0\",\"method\":\"notifications/message\"}\r\n\r\n",
            "event: message\r\ndata: {\"jsonrpc\":\"2.0\",\"id\":2,\r\n",
            "data: \"result\":{\"tools\":[{\"name\":\"fixture_status\"}],\"nextCursor\":\"next\"}}\r\n\r\n"
        );
        return (
            [("content-type", "text/event-stream; charset=utf-8")],
            event,
        )
            .into_response();
    }
    assert_eq!(body["params"]["cursor"], "next");
    Json(json!({"jsonrpc":"2.0","id":3,"result":{"tools":[
        {"name":"fixture_control","description":"Never execute this tool"},
        {"name":"auth_me","inputSchema":{"type":"object","properties":{}}}
    ]}}))
    .into_response()
}

#[tokio::test]
async fn checks_preserve_identity_across_throttling_and_refresh_token_rotation() {
    let calls = Arc::new(Mutex::new(0));
    let count = calls.clone();
    let token = move |Form(form): Form<Fields>| async move {
        let mut count = count.lock().unwrap();
        *count += 1;
        let mut reply = issued("current");
        if *count == 1 {
            reply["refresh_token"] = json!("first");
            return Json(reply).into_response();
        }
        assert_eq!(form.len(), 4);
        assert_eq!(form["client_id"], "fixture+app");
        assert_eq!(form["resource"], RESOURCE);
        assert_eq!(form["grant_type"], "refresh_token");
        assert_eq!(
            form["refresh_token"],
            if *count < 4 { "first" } else { "rotated" }
        );
        match *count {
            2 => (StatusCode::TOO_MANY_REQUESTS, [("retry-after", "900")]).into_response(),
            3 => {
                reply["refresh_token"] = json!("rotated");
                Json(reply).into_response()
            }
            4 => Json(reply).into_response(),
            _ => (
                StatusCode::BAD_REQUEST,
                Json(json!({"error":"invalid_grant"})),
            )
                .into_response(),
        }
    };
    let app = registration(
        Router::new()
            .route("/token", post(token))
            .route("/mcp", post(identity_server)),
    )
    .await;
    let owner = Uuid::new_v4();
    let mut grant = finish(&app, owner).await.unwrap();
    assert_eq!(grant.ensure_current().await, Ok(false));
    let identity = grant.verify_identity().await.unwrap();
    assert_eq!(*calls.lock().unwrap(), 1);
    grant.tokens.expires = std::time::SystemTime::now();
    assert_eq!(grant.ensure_current().await, Err(Failure::Limited(900)));
    for _ in 0..2 {
        assert_eq!(grant.ensure_current().await, Ok(true));
        assert_eq!(grant.verify_identity().await, Ok(identity));
        grant.tokens.expires = std::time::SystemTime::now();
    }
    for _ in 0..2 {
        assert_eq!(grant.ensure_current().await, Err(Failure::Reconnect));
    }
    assert_eq!(*calls.lock().unwrap(), 5);
}

#[tokio::test]
async fn token_exchange_fails_closed_on_untrusted_or_incomplete_responses() {
    for (response, expected) in [
        (
            Redirect::temporary("/other").into_response(),
            Failure::Unavailable,
        ),
        (
            StatusCode::SERVICE_UNAVAILABLE.into_response(),
            Failure::Unavailable,
        ),
        (
            ".".repeat(MAX_REPLY + 1).into_response(),
            Failure::Unavailable,
        ),
        (
            Json(json!({"error":"invalid_client"})).into_response(),
            Failure::Registration,
        ),
        (
            Json(json!({"error":"unknown"})).into_response(),
            Failure::Unavailable,
        ),
        (Json(json!({})).into_response(), Failure::Unavailable),
    ] {
        let one = Arc::new(Mutex::new(Some(response)));
        let handler = move || async move { one.lock().unwrap().take().unwrap() };
        let app = registration(Router::new().route("/token", post(handler))).await;
        assert_eq!(finish(&app, Uuid::new_v4()).await.err(), Some(expected));
    }
    for (key, value) in [
        ("expires_in", json!(0)),
        ("expires_in", json!(u64::MAX)),
        ("token_type", json!("Basic")),
        ("refresh_token", json!("")),
        ("refresh_token", json!("invalid header")),
        ("access_token", json!("invalid\nheader")),
    ] {
        let handler = move || async move {
            let mut reply = issued("valid");
            reply[key] = value;
            Json(reply)
        };
        let app = registration(Router::new().route("/token", post(handler))).await;
        assert_eq!(
            finish(&app, Uuid::new_v4()).await.err(),
            Some(Failure::Unavailable)
        );
    }
}
