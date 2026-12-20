//! Real routes, a disposable database, and only local provider responses.

use std::collections::HashMap;

use axum::extract::Query;
use axum::http::HeaderMap;
use reqwest::{Client, Response as Reply};
use serde_json::{Value, json};
use tokio::net::TcpListener;

use super::*;

const PROFILE: &str = "d4464fe5-f670-41c5-a3a0-becd71e938ff";
const OTHER: &str = "2abb7249-545c-4439-ac38-707b6a932f1c";
const SEARCH_KEY: &str = "fixture-only-key";

async fn fixture(router: Router) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, router).await });
    format!("http://{address}")
}

async fn brave(headers: HeaderMap, Query(query): Query<HashMap<String, String>>) -> Response {
    match headers
        .get("X-Subscription-Token")
        .and_then(|v| v.to_str().ok())
    {
        Some(SEARCH_KEY) => {}
        Some("quota-exhausted") => return StatusCode::TOO_MANY_REQUESTS.into_response(),
        Some("provider-unavailable") => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
        _ => return StatusCode::UNAUTHORIZED.into_response(),
    }
    assert_eq!(query["q"], "example (site:example.com)");
    Json(json!({"web":{"results":[]}})).into_response()
}

async fn tavily(headers: HeaderMap, Json(query): Json<Value>) -> Json<Value> {
    assert_eq!(headers["authorization"], "Bearer tavily-fixture");
    if query["query"] == "example" {
        return Json(json!({"results":[]}));
    }
    assert_eq!(
        query["include_domains"],
        json!(["printables.com", "models.example"])
    );
    Json(json!({"results":[
        {"title":"Cable clip","url":"https://www.printables.com/model/1","content":"A clip"},
        {"title":"Other clip","url":"https://models.example/items/2"},
        {"title":"Wrong site","url":"https://unselected.example/model/3"}
    ]}))
}

async fn searxng(
    headers: HeaderMap,
    axum::Form(form): axum::Form<HashMap<String, String>>,
) -> Json<Value> {
    assert!(!headers.contains_key("authorization"));
    assert!(!headers.contains_key("x-subscription-token"));
    if form["q"] == "example (site:example.com)" {
        return Json(json!({"results":[],"unresponsive_engines":[]}));
    }
    assert_eq!(form["pageno"], "2");
    let results: Vec<_> = (1..=13)
        .map(|i| {
            json!({
                "title":format!("Clip {i}"),"url":format!("https://printables.com/model/{i}")
            })
        })
        .collect();
    Json(json!({"results":results,"unresponsive_engines":[["other","timeout"]]}))
}

struct ApiClient {
    url: String,
    http: Client,
}

impl ApiClient {
    async fn start(pool: &PgPool, key: Option<u8>) -> Self {
        Self::with_providers(
            pool,
            key,
            Router::new()
                .route("/brave", get(brave))
                .route("/tavily", post(tavily))
                .route("/searxng", post(searxng)),
        )
        .await
    }

    async fn with_providers(pool: &PgPool, key: Option<u8>, routes: Router) -> Self {
        crate::migrate(pool).await.unwrap();
        let providers = fixture(routes).await;
        let url = fixture(router(Discover {
            pool: pool.clone(),
            providers: settings::enabled(true, false),
            builtin: Arc::new(communities::defaults()),
            vault: key.map(|byte| Arc::new(Vault([byte; 32]))),
            web: provider::WebSearch::fixture(&providers),
        }))
        .await;
        Self {
            url: format!("{url}/api/projects/discover"),
            http: Client::new(),
        }
    }

    async fn post(&self, path: &str, body: Value) -> Reply {
        self.http
            .post(format!("{}/{path}", self.url))
            .header("X-Prism3D-Profile", PROFILE)
            .json(&body)
            .send()
            .await
            .unwrap()
    }

    async fn edit(&self, body: Value) -> StatusCode {
        self.http
            .put(format!("{}/settings", self.url))
            .header("X-Prism3D-Profile", PROFILE)
            .json(&body)
            .send()
            .await
            .unwrap()
            .status()
    }

    async fn save(&self, provider: &str, key: &str) -> StatusCode {
        self.edit(json!({"action":"save_provider","provider":provider,"api_key":key}))
            .await
    }

    async fn providers(&self, profile: &str) -> Value {
        let reply = self
            .http
            .get(format!("{}/settings", self.url))
            .header("X-Prism3D-Profile", profile)
            .send()
            .await
            .unwrap();
        assert_eq!(reply.headers()["Cache-Control"], "private, no-store");
        let text = reply.text().await.unwrap();
        assert!(!text.contains(SEARCH_KEY) && !text.contains("tavily-fixture"));
        serde_json::from_str::<Value>(&text).unwrap()["providers"].take()
    }
}

#[tokio::test]
async fn bundled_search_pages_and_tests_without_a_vault_or_hosted_key() {
    let db = test_support::postgres().await;
    let api = ApiClient::start(&db.pool, None).await;
    let test = api.post("test", json!({"provider":"searxng"})).await;
    assert_eq!(test.status(), StatusCode::NO_CONTENT);
    let body = json!({"provider":"searxng","query":"clip","domains":["printables.com"],"page":2});
    let response = api.post("search", body).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()["Cache-Control"], "private, no-store");
    let page: Value = response.json().await.unwrap();
    assert_eq!(page["results"].as_array().unwrap().len(), 13);
    assert_eq!(page["partial"], true);
    assert_eq!(page["next_page"], 3);
    let leaked = api
        .post("test", json!({"provider":"searxng","api_key":SEARCH_KEY}))
        .await;
    assert_eq!(leaked.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        api.edit(json!({"action":"remove_provider","provider":"searxng"}))
            .await,
        StatusCode::UNPROCESSABLE_ENTITY
    );
}

#[tokio::test]
async fn a_saved_check_cannot_certify_a_replacement_connection() {
    let db = test_support::postgres().await;
    let editor = Arc::new(ApiClient::start(&db.pool, Some(7)).await);
    assert_eq!(
        editor.save("brave", SEARCH_KEY).await,
        StatusCode::NO_CONTENT
    );
    let original = editor.providers(PROFILE).await[1]["connection_revision"].clone();
    let replace = editor.clone();
    // Re-save even the same key during the upstream request, before its answer arrives.
    let routes = Router::new().route(
        "/brave",
        get(move || async move {
            assert_eq!(
                replace.save("brave", SEARCH_KEY).await,
                StatusCode::NO_CONTENT
            );
            Json(json!({"web":{"results":[]}}))
        }),
    );
    let tester = ApiClient::with_providers(&db.pool, Some(7), routes).await;
    let test = json!({"provider":"brave"});
    assert_eq!(
        tester.post("test", test.clone()).await.status(),
        StatusCode::CONFLICT
    );
    let current = editor.providers(PROFILE).await[1]["connection_revision"].clone();
    assert!(original.is_string() && current.is_string());
    assert_ne!(original, current);
    assert_eq!(
        editor.post("test", test).await.status(),
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        editor.providers(PROFILE).await[1]["connection_revision"],
        current
    );
}

#[tokio::test]
async fn tests_a_draft_key_without_changing_the_saved_provider() {
    let db = test_support::postgres().await;
    let api = ApiClient::start(&db.pool, Some(7)).await;
    for (key, status) in [
        (SEARCH_KEY, StatusCode::NO_CONTENT),
        ("", StatusCode::UNPROCESSABLE_ENTITY),
        ("not-the-key", StatusCode::UNPROCESSABLE_ENTITY),
        ("quota-exhausted", StatusCode::TOO_MANY_REQUESTS),
        ("provider-unavailable", StatusCode::BAD_GATEWAY),
    ] {
        let response = api
            .post("test", json!({"provider":"brave","api_key":key}))
            .await;
        assert_eq!(response.status(), status);
    }
    assert!(
        api.providers(PROFILE)
            .await
            .as_array()
            .unwrap()
            .iter()
            .all(|p| p["has_api_key"] == false)
    );
}

#[tokio::test]
async fn selected_provider_uses_only_its_own_profile_key_and_community_scope() {
    let db = test_support::postgres().await;
    let api = ApiClient::start(&db.pool, Some(7)).await;
    let add =
        json!({"action":"add_community","community":{"name":"Models","domain":"models.example"}});
    let (a, b, c) = tokio::join!(
        api.save("brave", SEARCH_KEY),
        api.save("tavily", "tavily-fixture"),
        api.edit(add),
    );
    assert_eq!([a, b, c], [StatusCode::NO_CONTENT; 3]);
    let saved = api.providers(PROFILE).await;
    for p in &saved.as_array().unwrap()[1..] {
        assert_eq!(p["has_api_key"], true);
        assert!(p["checked_at"].is_number());
    }
    let bytes: Vec<u8> =
        sqlx::query_scalar("select credential from discover_credentials where provider='brave'")
            .fetch_one(&db.pool)
            .await
            .unwrap();
    assert!(
        !bytes
            .windows(SEARCH_KEY.len())
            .any(|chunk| chunk == SEARCH_KEY.as_bytes())
    );
    assert!(
        api.providers(OTHER)
            .await
            .as_array()
            .unwrap()
            .iter()
            .all(|p| p["has_api_key"] == false)
    );
    let foreign = api
        .http
        .post(format!("{}/test", api.url))
        .header("X-Prism3D-Profile", OTHER)
        .json(&json!({"provider":"brave"}))
        .send()
        .await
        .unwrap();
    assert_eq!(foreign.status(), StatusCode::CONFLICT);
    let query =
        json!({"provider":"tavily","query":"clip","domains":["printables.com","models.example"]});
    let response = api.post("search", query.clone()).await;
    let page: Value = response.json().await.unwrap();
    assert_eq!(page["results"].as_array().unwrap().len(), 2);
    assert_eq!(page["results"][0]["snippet"], "A clip");
    assert_eq!(page["results"][1]["domain"], "models.example");
    assert!(page["next_page"].is_null());
    assert_eq!(
        api.edit(json!({"action":"remove_provider","provider":"tavily"}))
            .await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        api.post("search", query).await.status(),
        StatusCode::CONFLICT
    );
    assert_eq!(
        api.post("test", json!({"provider":"brave"})).await.status(),
        StatusCode::NO_CONTENT
    );
}

#[tokio::test]
async fn a_failed_replacement_keeps_the_saved_key_and_rotation_needs_a_new_one() {
    let db = test_support::postgres().await;
    let api = ApiClient::start(&db.pool, Some(7)).await;
    assert_eq!(api.save("brave", SEARCH_KEY).await, StatusCode::NO_CONTENT);
    assert_eq!(
        api.save("brave", "invalid-key").await,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(
        api.post("test", json!({"provider":"brave"})).await.status(),
        StatusCode::NO_CONTENT
    );
    let query = json!({"provider":"brave","query":"a ".repeat(80),"domains":["printables.com"]});
    let response = api.post("search", query.clone()).await;
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        response.json::<Value>().await.unwrap(),
        json!({"code":"scope_too_long"})
    );
    let rotated = ApiClient::start(&db.pool, Some(8)).await;
    assert_eq!(
        rotated.providers(PROFILE).await[1]["key_needs_replacement"],
        true
    );
    assert_eq!(
        rotated.post("search", query).await.status(),
        StatusCode::CONFLICT
    );
    assert_eq!(
        rotated.save("brave", SEARCH_KEY).await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        rotated.providers(PROFILE).await[1]["key_needs_replacement"],
        false
    );
}
