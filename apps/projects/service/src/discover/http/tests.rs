//! Real routes, a disposable database, and only local provider responses.

mod default_provider;
mod health;
mod ownership;
mod searxng_selection;

use std::collections::HashMap;

use axum::extract::Query;
use axum::http::HeaderMap;
use reqwest::{Client, Method, RequestBuilder, Response as Reply};
use serde_json::{Value, json};
use tokio::net::TcpListener;

use super::*;
use provider::searxng::fixture_config;

const PROFILE: &str = "d4464fe5-f670-41c5-a3a0-becd71e938ff";
const OTHER: &str = "2abb7249-545c-4439-ac38-707b6a932f1c";
const SEARCH_KEY: &str = "fixture-only-key";
const MALFORMED_KEY: &str = "fixture key with spaces";
const TAVILY_KEY: &str = "tavily-fixture";

fn fixture_vault() -> Arc<Vault> {
    let mut key = [0; 32];
    getrandom::fill(&mut key).expect("generate Discover fixture vault key");
    Arc::new(Vault(key))
}

async fn fixture(router: Router) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, router).await });
    format!("http://{address}")
}

fn brave_reply(key: &str) -> Response {
    if key == "unrecognized-reply" {
        return Json(json!({"error":"upstream error"})).into_response();
    }
    if key == "oversized-reply" {
        return Json(json!({
            "web":{"results":[]}, "padding":" ".repeat(512 * 1024)
        }))
        .into_response();
    }
    if key == "valid-empty-reply" {
        return Json(json!({"query":{"more_results_available":false}})).into_response();
    }
    StatusCode::UNAUTHORIZED.into_response()
}

async fn brave(headers: HeaderMap, Query(query): Query<HashMap<String, String>>) -> Response {
    assert_eq!(query["q"], "example (site:example.com)");
    assert_eq!(query["text_decorations"], "false");
    let key = headers["X-Subscription-Token"].to_str().unwrap();
    // Accept the malformed draft here so only local validation can reject it.
    if [SEARCH_KEY, MALFORMED_KEY].contains(&key) {
        return Json(json!({"web":{"results":[]}})).into_response();
    }
    if key == "quota-exhausted" {
        return StatusCode::TOO_MANY_REQUESTS.into_response();
    }
    if key == "provider-unavailable" {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    brave_reply(key)
}

async fn tavily(headers: HeaderMap, Json(query): Json<Value>) -> Json<Value> {
    assert_eq!(headers["authorization"], "Bearer tavily-fixture");
    if query["query"] == "example" {
        assert_eq!(query["include_domains"], json!(["example.com"]));
        return Json(json!({"results":[]}));
    }
    assert_eq!(query["query"], "clip");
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
    assert_eq!(form["engines"], "duckduckgo");
    assert!(!form.contains_key("categories"));
    if form["q"] == "example (site:example.com)" {
        return Json(json!({"results":[],"unresponsive_engines":[]}));
    }
    if form["q"] == "clip (site:space.snapmaker.com)" {
        return Json(json!({"results":[
            {"title":"Cable clip", "url":"https://space.snapmaker.com/en/models/42"},
            {"title":"Printer", "url":"https://shop.snapmaker.com/products/42"},
            {"title":"Imitation", "url":"https://space.snapmaker.com.example/models/42"}
        ]}));
    }
    assert_eq!(form["q"], "clip (site:printables.com)");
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
    async fn with_brave(pool: &PgPool) -> Self {
        let api = Self::start(pool, Some(fixture_vault())).await;
        assert_eq!(api.save("brave", SEARCH_KEY).await, StatusCode::NO_CONTENT);
        api
    }

    async fn start(pool: &PgPool, vault: Option<Arc<Vault>>) -> Self {
        Self::with_providers(
            pool,
            vault,
            Router::new()
                .route("/brave", get(brave))
                .route("/tavily", post(tavily))
                .route("/config", get(|| async { Json(fixture_config()) }))
                .route("/searxng", post(searxng)),
        )
        .await
    }

    async fn with_providers(pool: &PgPool, vault: Option<Arc<Vault>>, routes: Router) -> Self {
        crate::database::migrate(pool).await.unwrap();
        let providers = fixture(routes).await;
        let url = fixture(router(Discover {
            pool: pool.clone(),
            providers: settings::enabled(true, false),
            builtin: Arc::new(communities::defaults()),
            vault,
            web: provider::WebSearch::fixture(&providers),
        }))
        .await;
        Self {
            url: format!("{url}/api/projects/discover"),
            http: Client::new(),
        }
    }

    fn request(&self, method: Method, path: &str, profile: &str) -> RequestBuilder {
        self.http
            .request(method, format!("{}/{path}", self.url))
            .header("X-Prism3D-Profile", profile)
    }

    async fn post(&self, path: &str, body: Value) -> Reply {
        self.request(Method::POST, path, PROFILE)
            .json(&body)
            .send()
            .await
            .unwrap()
    }

    async fn page(&self, body: Value) -> Value {
        let response = self.post("search", body).await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers()["Cache-Control"], "private, no-store");
        response.json().await.unwrap()
    }

    async fn save_engines(&self, profile: &str, engines: &[&str]) -> Reply {
        self.request(Method::PUT, "searxng", profile)
            .json(&json!({"engines":engines}))
            .send()
            .await
            .unwrap()
    }

    async fn choose_duckduckgo(&self) {
        let reply = self.save_engines(PROFILE, &["duckduckgo"]).await;
        assert_eq!(reply.status(), StatusCode::NO_CONTENT);
    }

    async fn edit(&self, body: Value) -> StatusCode {
        self.edit_for(PROFILE, body).await
    }

    async fn edit_for(&self, profile: &str, body: Value) -> StatusCode {
        self.request(Method::PUT, "settings", profile)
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

    async fn remove(&self, choice: &Value) -> StatusCode {
        self.edit(json!({
            "action":"remove_provider", "provider":choice["id"],
            "connection_revision":choice["connection_revision"]
        }))
        .await
    }

    async fn choose_default(&self, profile: &str, provider: Option<&str>) -> StatusCode {
        self.edit_for(
            profile,
            json!({"action":"set_default_provider","default_provider":provider}),
        )
        .await
    }

    async fn test(&self, provider: &str) -> StatusCode {
        self.post("test", json!({"provider":provider}))
            .await
            .status()
    }

    async fn search(&self, query: &str) -> Reply {
        self.post(
            "search",
            json!({
                "provider":"brave", "query":query, "domains":["printables.com"]
            }),
        )
        .await
    }

    async fn settings(&self, profile: &str) -> Value {
        let reply = self
            .request(Method::GET, "settings", profile)
            .send()
            .await
            .unwrap();
        assert_eq!(reply.status(), StatusCode::OK);
        assert_eq!(reply.headers()["Cache-Control"], "private, no-store");
        let text = reply.text().await.unwrap();
        assert!(!text.contains(SEARCH_KEY) && !text.contains(TAVILY_KEY));
        serde_json::from_str(&text).unwrap()
    }

    async fn brave(&self) -> Value {
        self.settings(PROFILE).await["providers"][1].take()
    }
}

fn assert_unchecked(choice: &Value) {
    assert_eq!(choice.get("checked_at"), Some(&Value::Null));
    assert_eq!(choice.get("connection_error"), Some(&Value::Null));
}

fn assert_unconfigured(settings: &Value) {
    for choice in settings["providers"].as_array().unwrap() {
        assert_eq!(choice["has_api_key"], false);
        assert_eq!(choice["connection_revision"], "0");
        assert_unchecked(choice);
    }
}

fn assert_connected(choice: &Value) {
    assert_eq!(choice["has_api_key"], true);
    assert_eq!(choice["key_needs_replacement"], false);
    assert!(choice["checked_at"].is_i64());
    assert_eq!(choice.get("connection_error"), Some(&Value::Null));
}

#[tokio::test]
async fn all_five_public_communities_and_a_personal_site_can_be_searched_together() {
    let db = test_support::postgres().await;
    let providers = Router::new().route(
        "/searxng",
        post(|axum::Form(form): axum::Form<HashMap<String, String>>| async move {
            assert_eq!(
                form["q"],
                "clip (site:makerworld.com OR site:printables.com OR site:thingiverse.com OR site:myminifactory.com OR site:space.snapmaker.com OR site:models.example)"
            );
            Json(json!({"results":[
                {"title":"Community clip","url":"https://www.myminifactory.com/object/42"},
                {"title":"Club clip","url":"https://models.example/clip"}
            ]}))
        }),
    );
    let api = ApiClient::with_providers(
        &db.pool,
        None,
        providers.route("/config", get(|| async { Json(fixture_config()) })),
    )
    .await;
    api.choose_duckduckgo().await;
    let add = json!({"action":"add_community","community":{"name":"Model Club","domain":"models.example"}});
    assert_eq!(api.edit(add).await, StatusCode::NO_CONTENT);
    let settings = api.settings(PROFILE).await;
    let communities = settings["communities"].as_array().unwrap();
    assert!(
        communities
            .contains(&json!({"name":"MyMiniFactory","domain":"myminifactory.com","custom":false}))
    );
    let domains: Vec<_> = communities.iter().map(|site| &site["domain"]).collect();
    let page = api
        .page(json!({"provider":"searxng","query":"clip","domains":domains}))
        .await;
    assert_eq!(page["results"][0]["domain"], "myminifactory.com");
    assert_eq!(page["results"][1]["domain"], "models.example");
}

#[tokio::test]
async fn snapmaker_space_is_searchable_without_a_community_login_or_search_key() {
    let db = test_support::postgres().await;
    let api = ApiClient::start(&db.pool, None).await;
    api.choose_duckduckgo().await;
    let settings = api.settings(PROFILE).await;
    assert!(settings["communities"].as_array().unwrap().contains(
        &json!({"name":"Snapmaker Space","domain":"space.snapmaker.com","custom":false})
    ));
    let page = api
        .page(json!({
            "provider":"searxng","query":"clip","domains":["space.snapmaker.com"]
        }))
        .await;
    assert_eq!(page["results"].as_array().unwrap().len(), 1);
    assert_eq!(
        page["results"][0]["url"],
        "https://space.snapmaker.com/en/models/42"
    );
    assert_eq!(page["results"][0]["domain"], "space.snapmaker.com");
}

#[tokio::test]
async fn bundled_search_pages_and_tests_without_a_vault_or_hosted_key() {
    let db = test_support::postgres().await;
    let api = ApiClient::start(&db.pool, None).await;
    api.choose_duckduckgo().await;
    assert_eq!(api.test("searxng").await, StatusCode::OK);
    let mut body = json!({"provider":"searxng","query":"clip","domains":["printables.com"]});
    let first = api.page(body.clone()).await;
    body["page"] = json!(2);
    body["searxng_revision"] = first["searxng_revision"].clone();
    let page = api.page(body).await;
    assert_eq!(page["searxng_revision"], first["searxng_revision"]);
    assert_eq!(page["searxng_engines"], json!(["duckduckgo"]));
    assert_eq!(page["results"].as_array().unwrap().len(), 13);
    assert_eq!(page["partial"], true);
    assert!(page.get("failed_engines").is_none());
    assert_eq!(page["next_page"], 3);
    let leaked = api
        .post("test", json!({"provider":"searxng","api_key":SEARCH_KEY}))
        .await;
    assert_eq!(leaked.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let settings = api.settings(PROFILE).await;
    let bundled = &settings["providers"][0];
    assert_eq!(bundled["id"], "searxng");
    assert_unchecked(bundled);
    assert_eq!(api.remove(bundled).await, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn tests_a_draft_key_without_changing_the_saved_provider() {
    let db = test_support::postgres().await;
    let api = ApiClient::start(&db.pool, Some(fixture_vault())).await;
    for (key, status) in [
        (SEARCH_KEY, StatusCode::NO_CONTENT),
        ("", StatusCode::UNPROCESSABLE_ENTITY),
        (MALFORMED_KEY, StatusCode::UNPROCESSABLE_ENTITY),
        ("not-the-key", StatusCode::UNPROCESSABLE_ENTITY),
        ("quota-exhausted", StatusCode::TOO_MANY_REQUESTS),
        ("provider-unavailable", StatusCode::BAD_GATEWAY),
    ] {
        let response = api
            .post("test", json!({"provider":"brave","api_key":key}))
            .await;
        assert_eq!(response.status(), status, "draft case: {key}");
    }
    assert_unconfigured(&api.settings(PROFILE).await);
}
