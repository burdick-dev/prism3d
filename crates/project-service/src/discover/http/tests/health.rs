use std::sync::atomic::AtomicU16;
use std::sync::atomic::Ordering;

use tokio::sync::Notify;

use super::*;

#[tokio::test]
async fn save_verifies_before_creating_or_replacing_a_connection() {
    let db = test_support::postgres().await;
    let api = ApiClient::new(discover_fixture(&db.pool).await);
    for (key, expected) in [
        ("bad-key", StatusCode::UNPROCESSABLE_ENTITY),
        ("quota-exhausted", StatusCode::TOO_MANY_REQUESTS),
    ] {
        assert_eq!(api.save("brave", key).await, expected);
        let settings = api.read().await;
        assert_eq!(settings["provider"], Value::Null);
        assert_eq!(settings["has_api_key"], false);
        assert!(settings.get("status").is_none());
    }

    assert_eq!(api.save("mojeek", MOJEEK_KEY).await, StatusCode::NO_CONTENT);
    let saved = api.read().await;
    assert_eq!(saved["status"]["state"], "connected");
    assert!(
        saved["status"]["checked_at"]
            .as_str()
            .unwrap()
            .ends_with('Z')
    );
    for (key, expected) in [
        ("bad-key", StatusCode::UNPROCESSABLE_ENTITY),
        ("quota-exhausted", StatusCode::TOO_MANY_REQUESTS),
        ("provider-unavailable", StatusCode::BAD_GATEWAY),
        ("unrecognized-reply", StatusCode::BAD_GATEWAY),
    ] {
        assert_eq!(api.save("brave", key).await, expected);
        assert_eq!(api.read().await, saved);
    }
    assert_eq!(
        api.test(json!({"provider":"mojeek"})).await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        api.save("brave", "valid-empty-reply").await,
        StatusCode::NO_CONTENT
    );
}

#[tokio::test]
async fn previously_saved_credentials_stay_unchecked_until_the_first_test() {
    let db = test_support::postgres().await;
    let vault = fixture_vault();
    let providers = provider_fixture().await;
    let api = ApiClient::new(discover_with_vault(&db.pool, &providers, vault.clone()).await);
    let profile = PROFILE.parse().unwrap();
    let credential = vault.seal(profile, "brave", SEARCH_KEY).unwrap();
    sqlx::query(
        "insert into discover_settings (profile_id, provider, credential) values ($1, 'brave', $2)",
    )
    .bind(profile)
    .bind(credential)
    .execute(&db.pool)
    .await
    .unwrap();
    let before = api.read().await;
    assert_eq!(before["has_api_key"], true);
    assert_eq!(before["key_needs_replacement"], false);
    assert_eq!(before["status"]["state"], "not_connected");
    assert!(before["status"].get("checked_at").is_none());
    assert_eq!(
        api.test(json!({"provider":"brave"})).await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(api.read().await["status"]["state"], "connected");
}

async fn brave_response(
    State(status): State<Arc<AtomicU16>>,
    headers: HeaderMap,
) -> (StatusCode, Json<Value>) {
    if headers["X-Subscription-Token"] != SEARCH_KEY {
        return (StatusCode::UNAUTHORIZED, Json(json!({"error":"bad key"})));
    }
    let status = StatusCode::from_u16(status.load(Ordering::Relaxed)).unwrap();
    if status == StatusCode::TOO_MANY_REQUESTS {
        return (
            status,
            Json(json!({"error":"limit reached","key":SEARCH_KEY})),
        );
    }
    (status, Json(json!({"web":{"results":[]}})))
}

async fn discover_with_brave_status(pool: &PgPool, status: Arc<AtomicU16>) -> ApiClient {
    let providers = fixture(
        Router::new()
            .route("/brave", get(brave_response))
            .with_state(status),
    )
    .await;
    ApiClient::new(discover_with(pool, &providers).await)
}

#[tokio::test]
async fn a_rate_limited_search_returns_429_without_changing_saved_health() {
    let db = test_support::postgres().await;
    let status = Arc::new(AtomicU16::new(200));
    let api = discover_with_brave_status(&db.pool, status.clone()).await;
    assert_eq!(api.save("brave", SEARCH_KEY).await, StatusCode::NO_CONTENT);
    let connected = api.read().await;
    assert_eq!(connected["status"]["state"], "connected");

    status.store(429, Ordering::Relaxed);
    let response = api
        .request(Method::POST, "search")
        .json(&json!({"query":"clip","domains":["printables.com"]}))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);
    assert!(response.bytes().await.unwrap().is_empty());
    assert_eq!(api.read().await, connected);
}

#[tokio::test]
async fn saved_test_and_search_update_health_but_drafts_and_invalid_searches_do_not() {
    let db = test_support::postgres().await;
    let status = Arc::new(AtomicU16::new(200));
    let api = discover_with_brave_status(&db.pool, status.clone()).await;
    assert_eq!(api.save("brave", SEARCH_KEY).await, StatusCode::NO_CONTENT);
    let connected = api.read().await;
    assert_eq!(connected["status"]["state"], "connected");
    assert_eq!(
        api.test(json!({"provider":"brave","api_key":"bad-key"}))
            .await,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(api.read().await, connected);
    status.store(429, Ordering::Relaxed);
    assert_eq!(
        api.test(json!({"provider":"brave"})).await,
        StatusCode::TOO_MANY_REQUESTS
    );
    assert_eq!(api.read().await, connected);
    status.store(201, Ordering::Relaxed);
    assert_eq!(
        api.test(json!({"provider":"brave"})).await,
        StatusCode::BAD_GATEWAY
    );
    assert_eq!(api.read().await["status"]["state"], "not_connected");
    status.store(401, Ordering::Relaxed);
    assert_eq!(
        api.test(json!({"provider":"brave"})).await,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    let rejected = api.read().await;
    assert_eq!(rejected["status"]["state"], "not_connected");
    assert!(rejected["status"]["reason"].as_str().is_some());
    assert_eq!(rejected["has_api_key"], true);
    assert_eq!(api.search("").await, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        api.search(&"a ".repeat(80)).await,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(api.read().await, rejected);

    status.store(200, Ordering::Relaxed);
    assert_eq!(api.search("clip").await, StatusCode::OK);
    let recovered = api.read().await;
    assert_eq!(recovered["status"]["state"], "connected");
    assert!(recovered["status"].get("reason").is_none());
    status.store(201, Ordering::Relaxed);
    assert_eq!(api.search("clip").await, StatusCode::BAD_GATEWAY);
    let unexpected = api.read().await;
    assert_eq!(unexpected["status"]["state"], "not_connected");
    assert_eq!(
        unexpected["status"]["reason"],
        "The search provider did not return a usable response."
    );

    status.store(401, Ordering::Relaxed);
    assert_eq!(api.search("clip").await, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(api.read().await["status"]["state"], "not_connected");
    assert_eq!(
        api.update(json!({"action":"remove_provider"})).await,
        StatusCode::NO_CONTENT
    );
    assert!(api.read().await.get("status").is_none());
}

#[derive(Default)]
struct ProviderGate {
    entered: Notify,
    release: Notify,
}

impl ProviderGate {
    async fn pause_reply(&self) {
        self.entered.notify_one();
        self.release.notified().await;
    }

    async fn wait_for_request(&self) {
        tokio::time::timeout(std::time::Duration::from_secs(5), self.entered.notified())
            .await
            .expect("provider received the request");
    }
}

async fn slow_failed_search(
    State(gate): State<Arc<ProviderGate>>,
    Query(query): Query<HashMap<String, String>>,
) -> (StatusCode, Json<Value>) {
    if query["q"] == "slow (site:printables.com)" {
        gate.pause_reply().await;
        return (StatusCode::UNAUTHORIZED, Json(json!({})));
    }
    (StatusCode::OK, Json(json!({"web":{"results":[]}})))
}

#[tokio::test]
async fn an_older_search_cannot_replace_a_newer_check_or_connection() {
    let db = test_support::postgres().await;
    let gate = Arc::new(ProviderGate::default());
    let providers = fixture(
        Router::new()
            .route("/brave", get(slow_failed_search))
            .with_state(gate.clone()),
    )
    .await;
    let api = Arc::new(ApiClient::new(discover_with(&db.pool, &providers).await));
    assert_eq!(api.save("brave", SEARCH_KEY).await, StatusCode::NO_CONTENT);
    for replace in [false, true] {
        let client = api.clone();
        let old = tokio::spawn(async move { client.search("slow").await });
        gate.wait_for_request().await;
        if replace {
            assert_eq!(
                api.save("brave", "replacement-fixture-key").await,
                StatusCode::NO_CONTENT
            );
        } else {
            assert_eq!(
                api.test(json!({"provider":"brave"})).await,
                StatusCode::NO_CONTENT
            );
        }
        let current = api.read().await;
        assert_eq!(current["status"]["state"], "connected");
        gate.release.notify_one();
        assert_eq!(old.await.unwrap(), StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(api.read().await, current);
    }
}

async fn slow_verification(State(gate): State<Arc<ProviderGate>>) -> Json<Value> {
    gate.pause_reply().await;
    Json(json!({"web":{"results":[]}}))
}

#[tokio::test]
async fn removing_a_provider_cancels_a_pending_verified_save() {
    let db = test_support::postgres().await;
    let gate = Arc::new(ProviderGate::default());
    let providers = fixture(
        Router::new()
            .route("/brave", get(slow_verification))
            .with_state(gate.clone()),
    )
    .await;
    let api = Arc::new(ApiClient::new(discover_with(&db.pool, &providers).await));
    let client = api.clone();
    let save = tokio::spawn(async move { client.save("brave", SEARCH_KEY).await });
    gate.wait_for_request().await;
    assert_eq!(
        api.update(json!({"action":"remove_provider"})).await,
        StatusCode::NO_CONTENT
    );
    gate.release.notify_one();
    assert_eq!(save.await.unwrap(), StatusCode::CONFLICT);
    let removed = api.read().await;
    assert_eq!(removed["has_api_key"], false);
    assert!(removed.get("status").is_none());
}
