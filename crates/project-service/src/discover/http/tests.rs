//! Exercise the real search and settings routes against disposable storage and HTTP fixtures.

mod health;
mod ownership;

use std::collections::HashMap;
use std::sync::Arc;

use axum::Router;
use axum::extract::Query;
use axum::http::HeaderMap;
use reqwest::Client;
use reqwest::Method;
use reqwest::RequestBuilder;
use serde_json::Value;
use serde_json::json;
use tokio::net::TcpListener;

use super::*;

const PROFILE: &str = "d4464fe5-f670-41c5-a3a0-becd71e938ff";
const SEARCH_KEY: &str = "fixture-only-key";
const MOJEEK_KEY: &str = "mojeek-fixture-key";
const MALFORMED_KEY: &str = "fixture key with spaces";

struct ApiClient {
    client: Client,
    url: String,
    profile: &'static str,
}

impl ApiClient {
    fn new(url: String) -> Self {
        Self {
            client: Client::new(),
            url,
            profile: PROFILE,
        }
    }

    fn for_profile(&self, profile: &'static str) -> Self {
        Self {
            client: self.client.clone(),
            url: self.url.clone(),
            profile,
        }
    }

    fn request(&self, method: Method, path: &str) -> RequestBuilder {
        self.client
            .request(method, format!("{}/{path}", self.url))
            .header("X-Prism3D-Profile", self.profile)
    }

    async fn read(&self) -> Value {
        self.request(Method::GET, "settings")
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap()
            .json()
            .await
            .expect("settings response is JSON")
    }

    async fn update(&self, body: Value) -> StatusCode {
        self.write(Method::PUT, "settings", body).await
    }

    async fn write(&self, method: Method, path: &str, body: Value) -> StatusCode {
        self.request(method, path)
            .json(&body)
            .send()
            .await
            .expect("send Discover write request")
            .status()
    }

    async fn save(&self, provider: &str, key: &str) -> StatusCode {
        self.update(json!({"action":"save_provider","provider":provider,"api_key":key}))
            .await
    }

    async fn remove(&self, settings: &Value) -> StatusCode {
        self.update(
            json!({"action":"remove_provider","provider_revision":settings["provider_revision"]}),
        )
        .await
    }

    async fn test(&self, body: Value) -> StatusCode {
        self.write(Method::POST, "test", body).await
    }

    async fn search(&self, query: &str) -> StatusCode {
        self.write(
            Method::POST,
            "search",
            json!({"query":query, "domains":["printables.com"]}),
        )
        .await
    }
}

async fn fixture(router: Router) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, router).await });
    format!("http://{address}")
}

async fn provider_fixture() -> String {
    fixture(Router::new()
        .route("/brave", get(|headers: HeaderMap, Query(query): Query<HashMap<String, String>>| async move {
            match headers.get("X-Subscription-Token").and_then(|v| v.to_str().ok()) {
                // Accept the malformed draft here so only local validation can reject it.
                Some(SEARCH_KEY | MALFORMED_KEY) => {}
                Some("quota-exhausted") => return (StatusCode::TOO_MANY_REQUESTS, Json(json!({}))),
                Some("provider-unavailable") => return (StatusCode::SERVICE_UNAVAILABLE, Json(json!({}))),
                Some("unrecognized-reply") => return (StatusCode::OK, Json(json!({"error":"upstream error"}))),
                Some("oversized-reply") => return (StatusCode::OK, Json(json!({
                    "type":"search", "padding":" ".repeat(512 * 1024)
                }))),
                Some("valid-empty-reply") => return (StatusCode::OK, Json(json!({"type":"search"}))),
                _ => return (StatusCode::UNAUTHORIZED, Json(json!({}))),
            }
            assert_eq!(query["q"], "example (site:example.com)");
            assert_eq!(query["text_decorations"], "false");
            (StatusCode::OK, Json(json!({"web":{"results":[]}})))
        }))
        .route("/mojeek", get(|Query(query): Query<HashMap<String, String>>| async move {
            assert_eq!(query["api_key"], MOJEEK_KEY);
            if query["q"] == "example" {
                assert_eq!(query["fi"], ".example.com");
                return Json(json!({"response":{"status":"OK","results":[]}}));
            }
            assert_eq!(query["fi"], ".printables.com,.models.example");
            assert_eq!(query["q"], "clip");
            Json(json!({"response":{"status":"OK","results":[
                {"title":"Cable clip","url":"https://www.printables.com/model/1","desc":"A clip"},
                {"title":"Other clip","url":"https://models.example/items/2"},
                {"title":"Wrong site","url":"https://unselected.example/model/3"}
            ]}}))
        })))
        .await
}

async fn discover_fixture(pool: &PgPool) -> String {
    let providers = provider_fixture().await;
    discover_with(pool, &providers).await
}

fn fixture_vault() -> Arc<Vault> {
    let mut key = [0; 32];
    getrandom::fill(&mut key).expect("generate Discover fixture vault key");
    Arc::new(Vault(key))
}

async fn discover_with(pool: &PgPool, providers: &str) -> String {
    discover_with_vault(pool, providers, Some(fixture_vault())).await
}

async fn discover_with_vault(pool: &PgPool, providers: &str, vault: Option<Arc<Vault>>) -> String {
    crate::migrate(pool).await.unwrap();
    let url = fixture(router(Discover {
        pool: pool.clone(),
        builtin: Arc::new(communities::defaults()),
        vault,
        web: provider::WebSearch::fixture(providers),
    }))
    .await;
    format!("{url}/api/projects/discover")
}

#[tokio::test]
async fn draft_checks_validate_the_key_without_saving_a_provider() {
    let database = test_support::postgres().await;
    let api = ApiClient::new(discover_fixture(&database.pool).await);
    for (key, status) in [
        (SEARCH_KEY, StatusCode::NO_CONTENT),
        (MALFORMED_KEY, StatusCode::UNPROCESSABLE_ENTITY),
        ("not-the-key", StatusCode::UNPROCESSABLE_ENTITY),
        ("quota-exhausted", StatusCode::TOO_MANY_REQUESTS),
        ("provider-unavailable", StatusCode::BAD_GATEWAY),
    ] {
        assert_eq!(
            api.test(json!({"provider":"brave","api_key":key})).await,
            status,
            "draft case: {key}",
        );
    }
    let settings = api.read().await;
    assert_eq!(settings["provider"], Value::Null);
    assert_eq!(settings["has_api_key"], false);
}

#[tokio::test]
async fn saved_credentials_and_selected_domains_drive_transient_search() {
    let database = test_support::postgres().await;
    let url = discover_fixture(&database.pool).await;
    let client = Client::new();
    let write = |path, body| {
        client
            .post(format!("{url}/{path}"))
            .header("X-Prism3D-Profile", PROFILE)
            .json(&body)
            .send()
    };
    let save = |body| {
        client
            .put(format!("{url}/settings"))
            .header("X-Prism3D-Profile", PROFILE)
            .json(&body)
            .send()
    };
    assert!(
        save(json!({"action":"save_provider","provider":"brave","api_key":SEARCH_KEY}))
            .await
            .unwrap()
            .status()
            .is_success()
    );
    for (provider, status) in [
        ("brave", StatusCode::NO_CONTENT),
        ("mojeek", StatusCode::CONFLICT),
    ] {
        assert_eq!(
            write("test", json!({"provider":provider}))
                .await
                .unwrap()
                .status(),
            status
        );
    }
    assert_eq!(
        save(json!({"action":"save_provider","provider":"mojeek","api_key":MOJEEK_KEY}))
            .await
            .unwrap()
            .status(),
        StatusCode::NO_CONTENT
    );
    assert_eq!(save(json!({"action":"add_community","community":{"name":"Models","domain":"models.example"}}))
        .await.unwrap().status(), StatusCode::NO_CONTENT);
    assert_eq!(
        save(json!({"action":"save_provider","provider":"brave"}))
            .await
            .unwrap()
            .status(),
        StatusCode::UNPROCESSABLE_ENTITY
    );
    let query = json!({"query":"clip","domains":["printables.com","models.example"]});
    let response = write("search", query.clone()).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()["Cache-Control"], "private, no-store");
    let body: Value = response.json().await.unwrap();
    assert_eq!(
        body,
        json!({"results":[
            {"title":"Cable clip","url":"https://www.printables.com/model/1","domain":"printables.com","snippet":"A clip"},
            {"title":"Other clip","url":"https://models.example/items/2","domain":"models.example","snippet":null}
        ]})
    );
    let api = ApiClient::new(url.clone());
    let configured = api.read().await;
    assert_eq!(api.remove(&configured).await, StatusCode::NO_CONTENT);
    assert_eq!(api.read().await["communities"], configured["communities"]);
    assert_eq!(
        write("search", query).await.unwrap().status(),
        StatusCode::CONFLICT
    );
}
