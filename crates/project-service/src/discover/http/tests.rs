//! Exercise the real search and settings routes against disposable storage and HTTP fixtures.

use std::collections::HashMap;
use std::sync::Arc;

use axum::Router;
use axum::extract::Query;
use axum::http::HeaderMap;
use reqwest::Client;
use serde_json::Value;
use serde_json::json;
use tokio::net::TcpListener;

use super::*;

const PROFILE: &str = "d4464fe5-f670-41c5-a3a0-becd71e938ff";
const SEARCH_KEY: &str = "fixture-only-key";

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
                Some(SEARCH_KEY) => {}
                Some("quota-exhausted") => return (StatusCode::TOO_MANY_REQUESTS, Json(json!({}))),
                Some("provider-unavailable") => return (StatusCode::SERVICE_UNAVAILABLE, Json(json!({}))),
                _ => return (StatusCode::UNAUTHORIZED, Json(json!({}))),
            }
            assert_eq!(query["q"], "example (site:example.com)");
            assert_eq!(query["text_decorations"], "false");
            (StatusCode::OK, Json(json!({"web":{"results":[]}})))
        }))
        .route("/mojeek", get(|Query(query): Query<HashMap<String, String>>| async move {
            assert_eq!(query["api_key"], SEARCH_KEY);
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
    crate::migrate(pool).await.unwrap();
    let providers = provider_fixture().await;
    let url = fixture(router(Discover {
        pool: pool.clone(),
        builtin: Arc::new(communities::defaults()),
        vault: Some(Arc::new(Vault([7; 32]))),
        web: provider::WebSearch::fixture(&providers),
    }))
    .await;
    format!("{url}/api/projects/discover")
}

#[tokio::test]
async fn tests_a_draft_key_without_changing_the_saved_provider() {
    let database = test_support::postgres().await;
    let url = discover_fixture(&database.pool).await;
    let client = Client::new();
    for (key, status) in [
        (SEARCH_KEY, StatusCode::NO_CONTENT),
        ("not-the-key", StatusCode::UNPROCESSABLE_ENTITY),
        ("quota-exhausted", StatusCode::TOO_MANY_REQUESTS),
        ("provider-unavailable", StatusCode::BAD_GATEWAY),
    ] {
        assert_eq!(
            client
                .post(format!("{url}/test"))
                .header("X-Prism3D-Profile", PROFILE)
                .json(&json!({"provider":"brave","api_key":key}))
                .send()
                .await
                .unwrap()
                .status(),
            status,
        );
    }
    let settings: Value = client
        .get(format!("{url}/settings"))
        .header("X-Prism3D-Profile", PROFILE)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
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
        save(json!({"action":"save_provider","provider":"mojeek","api_key":SEARCH_KEY}))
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
    assert_eq!(
        save(json!({"action":"remove_provider"}))
            .await
            .unwrap()
            .status(),
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        write("search", query).await.unwrap().status(),
        StatusCode::CONFLICT
    );
}
