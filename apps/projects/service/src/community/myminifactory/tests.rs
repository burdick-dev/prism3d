use std::collections::HashMap;
use std::sync::Arc;
use std::sync::LazyLock;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use axum::http::{HeaderMap, StatusCode, Uri};
use axum::response::Redirect;
use axum::routing::post;
use axum::{Form, Json, Router};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use url::Url;

use super::{Client, Failure};

const CALLBACK: &str = "https://workshop.example/connect?req=a%2Bb&part=2";
const FUTURE: i64 = 4_102_444_800;
const TOKEN: &str = "fixture+access/only=";
static CLIENT_SECRET: LazyLock<String> = LazyLock::new(|| uuid::Uuid::new_v4().to_string());
type Fields = HashMap<String, String>;

async fn fixture(app: Router) -> Client {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await });
    Client::fixture(&base, "app".into(), CLIENT_SECRET.clone(), CALLBACK.into())
}

#[tokio::test]
async fn browser_gets_only_the_code_flow_parameters_at_the_fixed_authorization_page() {
    let client = fixture(Router::new()).await;
    let url = Url::parse(&client.authorization_url("state+&scope=modified")).unwrap();
    assert_eq!(
        url.origin().ascii_serialization(),
        "https://auth.myminifactory.com"
    );
    assert_eq!(url.path(), "/web/authorize");
    assert!(url.fragment().is_none());
    let query: Fields = url.query_pairs().into_owned().collect();
    assert_eq!(query.len(), 5);
    assert_eq!(query["response_type"], "code");
    assert_eq!(query["client_id"], "app");
    assert_eq!(query["redirect_uri"], CALLBACK);
    assert_eq!(query["state"], "state+&scope=modified");
    assert_eq!(query["scope"], "basic");
}

fn assert_authenticated(uri: Uri, headers: HeaderMap) {
    assert!(uri.query().is_none());
    let encoded = headers["authorization"]
        .to_str()
        .unwrap()
        .strip_prefix("Basic ")
        .expect("HTTP Basic authentication");
    let credentials = STANDARD.decode(encoded).unwrap();
    assert!(credentials == format!("app:{}", *CLIENT_SECRET).as_bytes());
    assert!(!headers.contains_key("user-agent"));
    assert!(!headers.contains_key("cookie"));
}

async fn exchange(uri: Uri, headers: HeaderMap, Form(form): Form<Fields>) -> Json<Value> {
    assert_authenticated(uri, headers);
    assert_eq!(form.len(), 3);
    assert_eq!(form["grant_type"], "authorization_code");
    assert_eq!(form["code"], "one+&only");
    assert_eq!(form["redirect_uri"], CALLBACK);
    Json(json!({
        "access_token": TOKEN, "token_type": "Bearer", "expires_in": 3600,
        "user_id": 123, "refresh_token": "fixture-ignore"
    }))
}

fn active(exp: i64) -> Value {
    json!({"active":true, "client_id":"app", "token_type":"Bearer", "exp":exp,
           "username":"ignored@example.invalid"})
}

async fn introspect(uri: Uri, headers: HeaderMap, Form(form): Form<Fields>) -> Json<Value> {
    assert_authenticated(uri, headers);
    assert_eq!(form.len(), 2);
    assert_eq!(form["token"], TOKEN);
    assert_eq!(form["token_type_hint"], "access_token");
    Json(active(FUTURE))
}

#[tokio::test]
async fn exchange_sends_authenticated_forms_and_never_extends_the_issued_lifetime() {
    let client = fixture(
        Router::new()
            .route("/v1/oauth/tokens", post(exchange))
            .route("/v1/oauth/introspect", post(introspect)),
    )
    .await;
    let now = || std::time::UNIX_EPOCH.elapsed().unwrap().as_secs() as i64;
    let before = now();
    let grant = client.exchange("one+&only").await.unwrap();
    assert_eq!(grant.token, TOKEN);
    assert!((before + 3600..=now() + 3600).contains(&grant.expires_at));
}

#[tokio::test]
async fn checking_a_saved_token_only_introspects_and_returns_the_verified_unix_expiry() {
    let client = fixture(Router::new().route("/v1/oauth/introspect", post(introspect))).await;
    assert_eq!(client.check(TOKEN).await.unwrap(), FUTURE);
}

async fn replies(issued: Value, checked: Value) -> Client {
    fixture(
        Router::new()
            .route(
                "/v1/oauth/tokens",
                post(move || async move { Json(issued) }),
            )
            .route(
                "/v1/oauth/introspect",
                post(move || async move { Json(checked) }),
            ),
    )
    .await
}

fn bearer() -> Value {
    json!({"access_token":TOKEN, "token_type":"bearer", "expires_in":3600})
}

#[tokio::test]
async fn exchange_needs_an_active_token_and_respects_an_earlier_introspected_expiry() {
    let client = replies(bearer(), json!({"active":false})).await;
    assert_eq!(client.exchange("code").await.err(), Some(Failure::Invalid));
    let earlier = std::time::UNIX_EPOCH.elapsed().unwrap().as_secs() as i64 + 60;
    let client = replies(bearer(), active(earlier)).await;
    assert_eq!(client.exchange("code").await.unwrap().expires_at, earlier);
}

#[tokio::test]
async fn inactive_expired_wrong_app_or_wrong_kind_means_reconnect() {
    for (name, value) in [
        ("active", json!(false)),
        ("exp", json!(0)),
        ("client_id", json!("another")),
        ("token_type", json!("refresh_token")),
    ] {
        let mut checked = active(FUTURE);
        checked[name] = value;
        let client = replies(bearer(), checked).await;
        assert_eq!(client.check(TOKEN).await, Err(Failure::Invalid), "{name}");
    }
}

#[tokio::test]
async fn incomplete_or_malformed_proof_is_not_confirmation_of_revocation() {
    for name in ["active", "client_id", "exp", "token_type"] {
        let mut checked = active(FUTURE);
        checked.as_object_mut().unwrap().remove(name);
        let client = replies(bearer(), checked).await;
        assert_eq!(
            client.check(TOKEN).await,
            Err(Failure::Unavailable),
            "{name}"
        );
    }
}

#[tokio::test]
async fn a_millisecond_timestamp_cannot_make_the_saved_token_look_valid_for_millennia() {
    let client = replies(bearer(), active(1_600_000_000_000)).await;
    assert_eq!(client.check(TOKEN).await, Err(Failure::Unavailable));
}

#[tokio::test]
async fn oauth_errors_override_success_fields_even_in_a_200_response() {
    let mut issued = bearer();
    issued["error"] = json!("invalid_grant");
    let client = replies(issued, active(FUTURE)).await;
    assert_eq!(client.exchange("code").await.err(), Some(Failure::Invalid));

    let mut checked = active(FUTURE);
    checked["error"] = json!("invalid_client");
    let client = replies(bearer(), checked).await;
    assert_eq!(client.check(TOKEN).await, Err(Failure::Unavailable));
}

#[tokio::test]
async fn bad_issuance_cannot_be_saved_even_if_introspection_would_succeed() {
    for (name, value) in [
        ("access_token", json!("")),
        ("access_token", json!("x".repeat(4097))),
        ("token_type", json!("refresh_token")),
        ("expires_in", json!(0)),
        ("expires_in", json!(i64::MAX)),
        ("expires_in", Value::Null),
    ] {
        let mut issued = bearer();
        issued[name] = value;
        let client = replies(issued, active(FUTURE)).await;
        assert!(client.exchange("code").await.is_err(), "{name}");
    }
}

#[tokio::test]
async fn malformed_codes_and_tokens_never_leave_projects() {
    let hits = Arc::new(AtomicUsize::new(0));
    let calls = hits.clone();
    let client = fixture(Router::new().fallback(move || async move {
        calls.fetch_add(1, Ordering::Relaxed);
        StatusCode::BAD_REQUEST
    }))
    .await;
    for bad in ["", " ", "bad\r\n", &"x".repeat(4097)] {
        assert_eq!(client.exchange(bad).await.err(), Some(Failure::Invalid));
        assert_eq!(client.check(bad).await, Err(Failure::Invalid));
    }
    assert_eq!(hits.load(Ordering::Relaxed), 0);
}

#[tokio::test]
async fn only_explicit_oauth_rejections_mean_the_grant_is_invalid() {
    for (status, error, expected) in [
        (400, "invalid_grant", Failure::Invalid),
        (401, "invalid_token", Failure::Invalid),
        (400, "invalid_client", Failure::Unavailable),
        (401, "invalid_client", Failure::Unavailable),
        (403, "unauthorized_client", Failure::Unavailable),
        (429, "invalid_token", Failure::Limited),
        (503, "invalid_token", Failure::Unavailable),
    ] {
        let status = StatusCode::from_u16(status).unwrap();
        let client = fixture(Router::new().fallback(move || async move {
            (
                status,
                Json(json!({"error":error,"error_description":"sensitive"})),
            )
        }))
        .await;
        assert_eq!(
            client.exchange("code").await.err().as_ref(),
            Some(&expected)
        );
        assert_eq!(client.check(TOKEN).await, Err(expected));
    }
}

#[tokio::test]
async fn redirects_do_not_replay_credentials_even_on_the_same_host() {
    let hits = Arc::new(AtomicUsize::new(0));
    let calls = hits.clone();
    let client = fixture(
        Router::new()
            .route(
                "/v1/oauth/introspect",
                post(|| async { Redirect::temporary("/forward") }),
            )
            .fallback(move || async move {
                calls.fetch_add(1, Ordering::Relaxed);
                Json(active(FUTURE))
            }),
    )
    .await;
    assert_eq!(client.check(TOKEN).await, Err(Failure::Unavailable));
    assert_eq!(hits.load(Ordering::Relaxed), 0);
}

#[tokio::test]
async fn oversized_replies_without_a_content_length_are_rejected() {
    let client = fixture(Router::new().fallback(|| async {
        let chunks = [active(FUTURE).to_string(), " ".repeat(16 * 1024)];
        axum::body::Body::from_stream(futures_util::stream::iter(
            chunks.map(Ok::<_, std::convert::Infallible>),
        ))
    }))
    .await;
    assert_eq!(client.check(TOKEN).await, Err(Failure::Unavailable));
}

#[tokio::test]
async fn a_stalled_request_has_a_deadline() {
    let client = fixture(Router::new().fallback(|| async {
        tokio::time::pause();
        std::future::pending::<()>().await
    }))
    .await;
    let result = tokio::time::timeout(Duration::from_secs(10), client.check(TOKEN)).await;
    assert_eq!(result.unwrap(), Err(Failure::Unavailable));
}
