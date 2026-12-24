//! Browser redirects and real database writes, with a local OAuth provider only.

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};

use axum::extract::Form;
use reqwest::{Client as Browser, Response};
use serde_json::{Value, json};
use tokio::net::TcpListener;

use super::*;
use crate::test_database::{database, sql};

const ORIGIN: &str = "https://workshop.example";
const CLIENT: &str = "workshop";
const SECRET: &str = "private-app-fixture";
const TOKEN: &str = "private-access-fixture";
const ADA: &str = "d4464fe5-f670-41c5-a3a0-becd71e938ff";
const GRACE: &str = "2abb7249-545c-4439-ac38-707b6a932f1c";

#[derive(Default)]
struct Provider {
    exchanges: AtomicUsize,
    invalid: std::sync::atomic::AtomicBool,
    limited: std::sync::atomic::AtomicBool,
    unavailable: std::sync::atomic::AtomicBool,
    entered: tokio::sync::Notify,
    release: tokio::sync::Notify,
}

async fn exchange(
    State(provider): State<Arc<Provider>>,
    Form(fields): Form<HashMap<String, String>>,
) -> (StatusCode, Json<Value>) {
    provider.exchanges.fetch_add(1, Ordering::SeqCst);
    if fields["code"] == "slow" {
        provider.entered.notify_one();
        provider.release.notified().await;
    }
    if fields["code"] == "refused" {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({"error":"invalid_grant","description":SECRET})),
        );
    }
    (
        StatusCode::OK,
        Json(json!({
            "user_id": 71, "token_type":"Bearer","access_token":TOKEN,
            "expires_in":3600,"refresh_token":"do-not-retain"
        })),
    )
}

async fn inspect_token(
    State(provider): State<Arc<Provider>>,
    Form(fields): Form<HashMap<String, String>>,
) -> (StatusCode, Json<Value>) {
    assert_eq!(fields["token"], TOKEN);
    if provider.unavailable.load(Ordering::SeqCst) {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({"error":TOKEN})),
        );
    }
    if provider.limited.load(Ordering::SeqCst) {
        return (StatusCode::TOO_MANY_REQUESTS, Json(json!({"error":TOKEN})));
    }
    (
        StatusCode::OK,
        Json(json!({
            "active":!provider.invalid.load(Ordering::SeqCst), "client_id":CLIENT,
            "token_type":"Bearer","exp":4_000_000_000_i64,"username":"private@example.invalid"
        })),
    )
}

async fn serve(app: Router) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await });
    format!("http://{address}")
}

struct App {
    browser: Browser,
    base: String,
    provider: Arc<Provider>,
}

impl App {
    async fn start(pool: &Pool) -> Self {
        let provider = Arc::new(Provider::default());
        let upstream = serve(
            Router::new()
                .route("/v1/oauth/tokens", post(exchange))
                .route("/v1/oauth/introspect", post(inspect_token))
                .with_state(provider.clone()),
        )
        .await;
        let mut key = [0; 32];
        getrandom::fill(&mut key).unwrap();
        let registration = Registration {
            client: myminifactory::Client::fixture(
                &upstream,
                CLIENT.into(),
                SECRET.into(),
                format!("{ORIGIN}{CALLBACK}"),
            ),
            vault: Vault(key),
            origin: ORIGIN.into(),
            client_id: CLIENT.into(),
        };
        let router = routes(pool.clone(), Some(registration))
            .merge(crate::discover::routes(pool.clone(), crate::Config::default()).unwrap());
        let server = serve(router).await;
        let browser = Browser::builder()
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .unwrap();
        Self {
            browser,
            base: format!("{server}/api/projects/community-accounts/myminifactory"),
            provider,
        }
    }

    async fn status(&self, profile: &str) -> Value {
        let response = self
            .browser
            .get(&self.base)
            .header("X-Prism3D-Profile", profile)
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let text = response.text().await.unwrap();
        for forbidden in [TOKEN, SECRET, "private@example.invalid", "do-not-retain"] {
            assert!(!text.contains(forbidden));
        }
        serde_json::from_str(&text).unwrap()
    }

    async fn action(&self, action: &str, revision: &str) -> Response {
        self.browser
            .post(format!("{}/{action}", self.base))
            .header("X-Prism3D-Profile", ADA)
            .header("Origin", ORIGIN)
            .json(&json!({"revision":revision}))
            .send()
            .await
            .unwrap()
    }

    async fn begin(&self, revision: &str) -> String {
        let response = self.action("connect", revision).await;
        assert_eq!(response.status(), StatusCode::OK);
        let body: Value = response.json().await.unwrap();
        let url = url::Url::parse(body["authorization_url"].as_str().unwrap()).unwrap();
        let params = url.query_pairs().collect::<HashMap<_, _>>();
        params["state"].to_string()
    }

    async fn finish(&self, profile: &str, state: &str, response: &str, expected: &str) {
        let reply = self
            .browser
            .get(format!("{}/callback?state={state}&{response}", self.base))
            .header("X-Prism3D-Profile", profile)
            .send()
            .await
            .unwrap();
        assert_eq!(reply.status(), StatusCode::SEE_OTHER);
        assert_eq!(reply.headers()["referrer-policy"], "no-referrer");
        assert_eq!(reply.headers()["cache-control"], "private, no-store");
        assert_eq!(
            reply.headers()["location"],
            format!("/settings?category=projects&community={expected}#community-accounts")
        );
        assert!(reply.bytes().await.unwrap().is_empty());
    }

    async fn connected(&self) -> Value {
        let state = self.begin("0").await;
        self.finish(ADA, &state, "code=ok", "connected").await;
        let saved = self.status(ADA).await;
        assert_eq!(saved["status"], "connected");
        assert!(saved["checked_at"].is_i64());
        saved
    }
}

#[tokio::test]
async fn consent_is_profile_bound_one_time_and_expires_before_exchange() {
    let db = database().await;
    let app = App::start(&db.pool).await;
    let original = app.begin("0").await;
    let current = app.begin("0").await;
    assert_ne!(original, current);
    app.finish(ADA, &current, "state=duplicate&code=invalid", "failed")
        .await;
    app.finish(ADA, &original, "code=superseded", "stale").await;
    app.finish(GRACE, &current, "code=other", "stale").await;
    app.finish(ADA, &current, "error=access_denied", "cancelled")
        .await;
    app.finish(ADA, &current, "code=replay", "stale").await;
    let late = app.begin("0").await;
    sql!(
        &db.pool,
        query,
        "update community_accounts set pending_until = '2000-01-01T00:00:00.000000Z'",
        [],
        execute
    )
    .unwrap();
    app.finish(ADA, &late, "code=late", "stale").await;
    assert_eq!(app.provider.exchanges.load(Ordering::SeqCst), 0);
    assert_eq!(app.status(ADA).await["status"], "not_connected");
}

#[tokio::test]
async fn verified_grant_is_private_encrypted_and_disconnected_without_touching_search() {
    let db = database().await;
    let app = App::start(&db.pool).await;
    let saved = app.connected().await;
    let revision = saved["revision"].as_str().unwrap();
    assert_eq!(app.status(GRACE).await["status"], "not_connected");
    let sealed: Vec<u8> = sql!(
        &db.pool,
        query_scalar,
        "select credential from community_accounts",
        [],
        fetch_one
    )
    .unwrap();
    assert!(
        !sealed
            .windows(TOKEN.len())
            .any(|part| part == TOKEN.as_bytes())
    );
    let discover = app
        .base
        .trim_end_matches("/community-accounts/myminifactory");
    let settings: Value = app
        .browser
        .get(format!("{discover}/discover/settings"))
        .header("X-Prism3D-Profile", ADA)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(
        settings["providers"]
            .as_array()
            .unwrap()
            .iter()
            .all(|p| p["has_api_key"] == false)
    );
    assert!(!settings.to_string().contains(TOKEN)); // allow-text-assert: the account token is a secret
    let independent = Uuid::new_v4().as_bytes().to_vec();
    sql!(
        &db.pool,
        query,
        "insert into discover_credentials(profile_id,provider,credential) values ($1,'brave',$2)",
        [ADA.parse::<Uuid>().unwrap(), independent.as_slice()],
        execute
    )
    .unwrap();
    assert_eq!(
        app.action("test", revision).await.status(),
        StatusCode::NO_CONTENT
    );
    let pending = app.begin(revision).await;
    assert_eq!(
        app.action("disconnect", revision).await.status(),
        StatusCode::NO_CONTENT
    );
    app.finish(ADA, &pending, "code=old", "stale").await;
    assert_eq!(app.status(ADA).await["status"], "not_connected");
    let kept: Vec<u8> = sql!(
        &db.pool,
        query_scalar,
        "select credential from discover_credentials",
        [],
        fetch_one
    )
    .unwrap();
    assert_eq!(kept, independent);
}

#[tokio::test]
async fn only_a_verified_replacement_can_change_the_saved_grant() {
    let db = database().await;
    let app = App::start(&db.pool).await;
    let saved = app.connected().await;
    let revision = saved["revision"].as_str().unwrap();
    let state = app.begin(revision).await;
    app.finish(ADA, &state, "code=refused", "failed").await;
    app.finish(ADA, &state, "code=ok", "stale").await;
    assert_eq!(app.status(ADA).await, saved);
    app.provider.unavailable.store(true, Ordering::SeqCst);
    let outage = app.action("test", revision).await;
    assert_eq!(outage.status(), StatusCode::BAD_GATEWAY);
    assert!(outage.bytes().await.unwrap().is_empty());
    assert_eq!(app.status(ADA).await, saved);
    app.provider.unavailable.store(false, Ordering::SeqCst);
    app.provider.limited.store(true, Ordering::SeqCst);
    let limited = app.begin(revision).await;
    app.finish(ADA, &limited, "code=limited", "limited").await;
    assert_eq!(
        app.action("test", revision).await.status(),
        StatusCode::TOO_MANY_REQUESTS
    );
    assert_eq!(app.status(ADA).await, saved);
    app.provider.limited.store(false, Ordering::SeqCst);
    app.provider.invalid.store(true, Ordering::SeqCst);
    assert_eq!(
        app.action("test", revision).await.status(),
        StatusCode::GONE
    );
    assert_eq!(app.status(ADA).await["status"], "expired");
    app.provider.invalid.store(false, Ordering::SeqCst);
    let state = app.begin(revision).await;
    app.finish(ADA, &state, "code=new", "connected").await;
    assert_eq!(
        app.action("disconnect", revision).await.status(),
        StatusCode::CONFLICT
    );
    assert_eq!(app.status(ADA).await["status"], "connected");
}

#[tokio::test]
async fn disconnect_wins_even_if_the_callback_is_already_exchanging_a_code() {
    let db = database().await;
    let app = App::start(&db.pool).await;
    let saved = app.connected().await;
    let revision = saved["revision"].as_str().unwrap();
    let state = app.begin(revision).await;
    tokio::join!(app.finish(ADA, &state, "code=slow", "stale"), async {
        tokio::time::timeout(
            std::time::Duration::from_secs(5),
            app.provider.entered.notified(),
        )
        .await
        .expect("provider received the code");
        app.finish(ADA, &state, "code=replay", "stale").await;
        assert_eq!(
            app.action("disconnect", revision).await.status(),
            StatusCode::NO_CONTENT
        );
        app.provider.release.notify_one();
    });
    assert_eq!(app.provider.exchanges.load(Ordering::SeqCst), 2);
    assert_eq!(app.status(ADA).await["status"], "not_connected");
}

#[tokio::test]
async fn copied_ciphertext_and_expired_tokens_cannot_authorize_an_account() {
    let db = database().await;
    let app = App::start(&db.pool).await;
    let saved = app.connected().await;
    let revision = saved["revision"].as_str().unwrap();
    sql!(
        &db.pool,
        query,
        "insert into community_accounts (profile_id,service,revision,credential,checked_at,expires_at)
         select $1,service,revision,credential,checked_at,expires_at from community_accounts",
        [GRACE.parse::<Uuid>().unwrap()],
        execute
    )
    .unwrap();
    assert_eq!(app.status(GRACE).await["status"], "expired");
    assert_eq!(app.status(ADA).await, saved);
    sql!(
        &db.pool,
        query,
        "update community_accounts set expires_at = 1",
        [],
        execute
    )
    .unwrap();
    assert_eq!(app.status(ADA).await["status"], "expired");
    assert_eq!(
        app.action("test", revision).await.status(),
        StatusCode::GONE
    );
    let disabled = serve(routes(db.pool.clone(), None)).await;
    let mut offline = app;
    offline.base = format!("{disabled}/api/projects/community-accounts/myminifactory");
    assert_eq!(offline.status(ADA).await["enabled"], false);
    assert_eq!(
        offline.action("disconnect", revision).await.status(),
        StatusCode::NO_CONTENT
    );
    assert_eq!(offline.status(GRACE).await["status"], "expired");
}

#[tokio::test]
async fn unavailable_storage_cannot_leak_the_query_or_start_an_exchange() {
    let db = database().await;
    let app = App::start(&db.pool).await;
    let state = app.begin("0").await;
    sql!(
        &db.pool,
        query,
        "drop table community_accounts",
        [],
        execute
    )
    .unwrap();
    app.finish(ADA, &state, "code=private-auth-code", "failed")
        .await;
    assert_eq!(app.provider.exchanges.load(Ordering::SeqCst), 0);
    let response = app.action("connect", "0").await;
    assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
    assert!(response.bytes().await.unwrap().is_empty());
}
