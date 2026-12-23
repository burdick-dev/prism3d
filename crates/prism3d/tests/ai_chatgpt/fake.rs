//! OpenAI's accounts service and models list as a ChatGPT plan reaches them, in their documented
//! shapes, so no test signs in to ChatGPT (ADR 0027). Each sign-in's code names how it goes, and a
//! code named here goes no other way: `short` expires at once, as do `short-paused`, whose refresh
//! waits to be resumed, `short-revoked`, which can't be refreshed, and `short-broken`, whose
//! refresh fails; `plan-free` lacks the plan scope, `limit` and `unshared` are refused by the
//! models list, `wrong-nonce` is for another sign-in, `denied` and `moved` are never redeemed, and
//! `stuck` can't be revoked. Any other code is a sign-in that goes well. The models list and the
//! model answer only an access token this service issued.
//! A plan's model reads a file in a stream; the model `spent` has used up the plan's usage.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering;

use axum::Form;
use axum::Json;
use axum::Router;
use axum::extract::State;
use axum::http::HeaderMap;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::response::Response;
use axum::routing::get;
use axum::routing::post;
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use jsonwebtoken::Algorithm;
use jsonwebtoken::EncodingKey;
use jsonwebtoken::Header;
use rsa::PrivateKey;
use rsa::pkcs8::EncodePrivateKey;
use rsa::traits::PublicKeyParts;
use serde::Deserialize;
use serde_json::Value;
use serde_json::json;
use sha2::Digest;

pub const CLIENT_ID: &str = "oaiapp_test";
/// The client ids a sign-in is redeemed with: the one kept, and one a second first sign-in is given.
const CLIENT_IDS: [&str; 2] = [CLIENT_ID, "oaiapp_other"];
const PLAN_SCOPE: &str =
    "openid profile email offline_access resource.invoke chatgpt.tokens.use.direct";

/// What a started sign-in told ChatGPT, as the browser would carry it there.
struct Started {
    nonce: String,
    challenge: String,
}

#[derive(Clone, Default)]
pub struct Accounts {
    /// The fake's base address, as `http://host:port`.
    pub base: String,
    started: Arc<Mutex<HashMap<String, Started>>>,
    refreshes: Arc<AtomicUsize>,
    pub refreshing: Arc<tokio::sync::Notify>,
    pub resume: Arc<tokio::sync::Notify>,
    pub reads: Arc<AtomicUsize>,
    revoked: Arc<Mutex<Vec<String>>>,
    /// The access tokens issued, which alone the models list and the model answer.
    issued: Arc<Mutex<Vec<String>>>,
    /// Whether discovery names a revocation endpoint on another host, which is never reached.
    pub elsewhere: Arc<std::sync::atomic::AtomicBool>,
}

impl Accounts {
    /// The person approved Prism3D at ChatGPT: the code it gives back redeems the sign-in.
    pub fn approve(&self, code: &str, nonce: &str, challenge: &str) {
        let started = Started {
            nonce: nonce.to_string(),
            challenge: challenge.to_string(),
        };
        self.started
            .lock()
            .expect("started")
            .insert(code.to_string(), started);
    }

    /// The refresh tokens revoked, in order.
    pub fn revoked(&self) -> Vec<String> {
        self.revoked.lock().expect("revoked").clone()
    }

    pub fn refreshes(&self) -> usize {
        self.refreshes.load(Ordering::SeqCst)
    }

    /// Issues an access token, which the models list and the model then answer.
    fn issue(&self, token: String) -> String {
        self.issued.lock().expect("issued").push(token.clone());
        token
    }

    /// The access token a request carries, if this service issued it.
    fn bearer(&self, headers: &HeaderMap) -> Option<String> {
        let sent = headers.get("authorization")?.to_str().ok()?;
        let token = sent.strip_prefix("Bearer ")?;
        let issued = self.issued.lock().expect("issued");
        issued.iter().find(|issued| *issued == token).cloned()
    }
}

/// Serves the fake accounts service and models list.
pub async fn accounts() -> Accounts {
    let mut accounts = Accounts::default();
    let router = Router::new()
        .route("/api/accounts/oauth/token", post(token))
        .route("/.well-known/jwks.json", get(jwks))
        .route("/.well-known/openid-configuration", get(discovery))
        .route("/api/accounts/oauth/revoke", post(revoke))
        .route("/v1/models", get(models))
        .route("/v1/responses", post(responses));
    let (listener, base) = bind().await;
    accounts.base = base;
    let state = accounts.clone();
    tokio::spawn(async move {
        axum::serve(listener, router.with_state(state))
            .await
            .expect("serve fake")
    });
    accounts
}

async fn bind() -> (tokio::net::TcpListener, String) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind fake");
    let base = format!(
        "http://127.0.0.1:{}",
        listener.local_addr().expect("addr").port()
    );
    (listener, base)
}

struct SigningKey {
    pem: String,
    n: String,
    e: String,
}

/// One RSA key for every test: generating one is slow, and it holds no state.
fn signing_key() -> &'static SigningKey {
    static KEY: OnceLock<SigningKey> = OnceLock::new();
    KEY.get_or_init(|| {
        let private = PrivateKey::new(&mut getrandom::SysRng, 2048).expect("test key");
        SigningKey {
            pem: private
                .to_pkcs8_pem(rsa::pkcs8::LineEnding::LF)
                .expect("pem")
                .to_string(),
            n: URL_SAFE_NO_PAD.encode(private.n().to_be_bytes()),
            e: URL_SAFE_NO_PAD.encode(private.e().to_be_bytes()),
        }
    })
}

async fn jwks() -> Json<Value> {
    let key = signing_key();
    Json(
        json!({ "keys": [{ "kty": "RSA", "kid": "fake", "alg": "RS256", "n": key.n, "e": key.e }] }),
    )
}

async fn discovery(State(accounts): State<Accounts>) -> Json<Value> {
    let base = if accounts.elsewhere.load(Ordering::SeqCst) {
        "https://elsewhere.example"
    } else {
        &accounts.base
    };
    Json(json!({
        "issuer": accounts.base,
        "revocation_endpoint": format!("{base}/api/accounts/oauth/revoke"),
    }))
}

#[derive(Deserialize)]
struct RevokeForm {
    token: String,
    token_type_hint: String,
    client_id: String,
}

/// Revokes a refresh token; the `stuck` sign-in's can't be.
async fn revoke(State(accounts): State<Accounts>, Form(form): Form<RevokeForm>) -> StatusCode {
    assert_eq!(form.token_type_hint, "refresh_token");
    assert_eq!(form.client_id, CLIENT_ID);
    if form.token == "refresh-stuck" {
        return StatusCode::INTERNAL_SERVER_ERROR;
    }
    accounts.revoked.lock().expect("revoked").push(form.token);
    StatusCode::OK
}

#[derive(Deserialize)]
struct TokenForm {
    grant_type: String,
    client_id: String,
    resource: String,
    code: Option<String>,
    code_verifier: Option<String>,
    redirect_uri: Option<String>,
    refresh_token: Option<String>,
}

fn refused(error: &str) -> Response {
    (StatusCode::BAD_REQUEST, Json(json!({ "error": error }))).into_response()
}

async fn token(State(accounts): State<Accounts>, Form(form): Form<TokenForm>) -> Response {
    assert_eq!(form.resource, "https://api.openai.com/v1");
    assert!(CLIENT_IDS.contains(&form.client_id.as_str()));
    match form.grant_type.as_str() {
        "authorization_code" => redeem(&accounts, &form),
        "refresh_token" => refresh(&accounts, &form).await,
        other => panic!("unexpected grant {other}"),
    }
}

/// Redeems a code once, for the verifier of the sign-in that started it.
fn redeem(accounts: &Accounts, form: &TokenForm) -> Response {
    assert_eq!(
        form.redirect_uri.as_deref(),
        Some("http://127.0.0.1:1455/auth/callback")
    );
    let code = form.code.clone().expect("a code");
    if let Some(refused) = refused_code(&code) {
        return refused;
    }
    match verified(accounts, form, &code) {
        Some(started) => issued(accounts, form, &code, &started),
        None => refused("invalid_grant"),
    }
}

/// How a code that never reaches its sign-in is answered.
fn refused_code(code: &str) -> Option<Response> {
    if code == "moved" {
        let to = [(axum::http::header::LOCATION, "/api/accounts/oauth/token")];
        return Some((StatusCode::TEMPORARY_REDIRECT, to).into_response());
    }
    (code == "denied").then(|| refused("invalid_client"))
}

/// The sign-in `code` was approved for, taken once, if the verifier matches its challenge.
fn verified(accounts: &Accounts, form: &TokenForm, code: &str) -> Option<Started> {
    let started = accounts.started.lock().expect("started").remove(code)?;
    let verifier = form.code_verifier.as_deref().expect("a verifier");
    let challenge = URL_SAFE_NO_PAD.encode(sha2::Sha256::digest(verifier.as_bytes()));
    (challenge == started.challenge).then_some(started)
}

/// The tokens a redeemed code is answered with.
fn issued(accounts: &Accounts, form: &TokenForm, code: &str, started: &Started) -> Response {
    let nonce = match code == "wrong-nonce" {
        true => format!("{}-other", started.nonce),
        false => started.nonce.clone(),
    };
    let scope = match code == "plan-free" {
        true => "openid profile email offline_access",
        false => PLAN_SCOPE,
    };
    let short = ["short", "short-paused", "short-revoked", "short-broken"];
    let expires_in = if short.contains(&code) { 0 } else { 3600 };
    Json(json!({
        "access_token": accounts.issue(format!("access-{code}")),
        "refresh_token": format!("refresh-{code}"),
        "id_token": id_token(&accounts.base, &form.client_id, &nonce),
        "token_type": "Bearer",
        "expires_in": expires_in,
        "scope": scope,
    }))
    .into_response()
}

/// Refreshes slowly enough that a second request for the same sign-in arrives meanwhile.
async fn refresh(accounts: &Accounts, form: &TokenForm) -> Response {
    accounts.refreshes.fetch_add(1, Ordering::SeqCst);
    let refresh_token = form.refresh_token.as_deref().expect("a refresh token");
    if refresh_token == "refresh-short-paused" {
        accounts.refreshing.notify_one();
        accounts.resume.notified().await;
    } else {
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    }
    if refresh_token == "refresh-short-revoked" {
        return refused("refresh_token_reused");
    }
    if refresh_token == "refresh-short-broken" {
        return refused("server_error");
    }
    let renewed = accounts.issue("access-renewed".to_string());
    Json(json!({ "access_token": renewed, "expires_in": 3600, "token_type": "Bearer" }))
        .into_response()
}

fn id_token(issuer: &str, client_id: &str, nonce: &str) -> String {
    let mut header = Header::new(Algorithm::RS256);
    header.kid = Some("fake".to_string());
    let claims = json!({
        "iss": issuer,
        "aud": client_id,
        "sub": "user-1",
        "exp": jsonwebtoken::get_current_timestamp() + 600,
        "nonce": nonce,
    });
    let key = EncodingKey::from_rsa_pem(signing_key().pem.as_bytes()).expect("pem");
    jsonwebtoken::encode(&header, &claims, &key).expect("sign")
}

/// The models a ChatGPT plan lists, or why it refuses.
async fn models(State(accounts): State<Accounts>, headers: HeaderMap) -> Response {
    let Some(bearer) = accounts.bearer(&headers) else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    let refusal = |status: StatusCode, code: &str| {
        (
            status,
            Json(json!({ "error": { "code": code, "message": "refused" } })),
        )
            .into_response()
    };
    if bearer == "access-limit" {
        return refusal(
            StatusCode::TOO_MANY_REQUESTS,
            "subscription_sharing_usage_limit_exceeded",
        );
    }
    if bearer == "access-unshared" {
        return refusal(
            StatusCode::FORBIDDEN,
            "subscription_sharing_user_not_eligible",
        );
    }
    Json(json!({ "models": [
        { "slug": "gpt-5.5", "display_name": "GPT-5.5", "visibility": "list" },
        { "slug": "gpt-5.5-mini", "display_name": "GPT-5.5 mini", "visibility": "list" },
        { "slug": "internal", "display_name": "Internal", "visibility": "hide" },
    ] }))
    .into_response()
}

/// A model reading a file through the plan: only streamed, never stored, as the route requires.
async fn responses(
    State(accounts): State<Accounts>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    accounts.reads.fetch_add(1, Ordering::SeqCst);
    if accounts.bearer(&headers).is_none() {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    assert_eq!(
        (&body["stream"], &body["store"]),
        (&json!(true), &json!(false))
    );
    let ending = match body["model"].as_str() {
        Some("spent") => json!({ "type": "response.failed", "response": { "status": "failed",
            "error": { "code": "subscription_sharing_usage_limit_exceeded" } } }),
        _ => {
            let found = json!({ "purchase": true, "seller": "Polymaker", "order_number": null,
                "order_date": null, "invoice_date": null, "currency": "USD", "lines": [
                { "name": "PolyTerra PLA", "detail": null, "sku": null, "quantity": 1,
                  "total": 19.99, "gift": false, "filament": null }] });
            json!({ "type": "response.completed", "response": { "status": "completed",
                "output": [{ "type": "message", "content": [
                    { "type": "output_text", "text": found.to_string() }] }] } })
        }
    };
    let events = format!(
        "event: response.created\ndata: {{\"type\":\"response.created\"}}\n\ndata: {ending}\n\n"
    );
    ([("content-type", "text/event-stream")], events).into_response()
}
