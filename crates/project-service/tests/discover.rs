use std::net::SocketAddr;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use project_service::Config;
use project_service::start_configured;
use reqwest::Client;
use reqwest::StatusCode;
use serde_json::Value;
use serde_json::json;

const ADA: &str = "d4464fe5-f670-41c5-a3a0-becd71e938ff";
const GRACE: &str = "2abb7249-545c-4439-ac38-707b6a932f1c";

fn deployment(key: u8) -> Config {
    Config::from_lookup(|name| (name == "PROJECT_DISCOVER_KEY").then(|| STANDARD.encode([key; 32])))
        .unwrap()
}

async fn update(client: &Client, url: &str, body: Value) -> StatusCode {
    client
        .put(format!("{url}/settings"))
        .header("X-Prism3D-Profile", ADA)
        .json(&body)
        .send()
        .await
        .unwrap()
        .status()
}

async fn read(client: &Client, url: &str) -> Value {
    client
        .get(format!("{url}/settings"))
        .header("X-Prism3D-Profile", ADA)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap()
}

async fn serve(url: &str, config: Config) -> (Client, String) {
    let bind: SocketAddr = "127.0.0.1:0".parse().unwrap();
    let (listener, router) = start_configured(url, bind, config).await.expect("start");
    let address = listener.local_addr().expect("address");
    tokio::spawn(async move { axum::serve(listener, router).await });
    (
        Client::new(),
        format!("http://{address}/api/projects/discover"),
    )
}

#[tokio::test]
async fn settings_are_private_to_a_profile_and_never_return_the_key() {
    let postgres = test_support::postgres().await;
    let (client, url) = serve(&postgres.url, deployment(1)).await;
    let settings = format!("{url}/settings");
    let anonymous = client.get(&settings).send().await.unwrap();
    assert_eq!(anonymous.status(), StatusCode::UNAUTHORIZED);
    let key = "test-only-search-key";
    assert_eq!(
        update(
            &client,
            &url,
            json!({"action":"save_provider","provider":"mojeek","api_key":key})
        )
        .await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        update(
            &client,
            &url,
            json!({
                "action":"add_community","community":{"domain":"Models.Example","name":"Model Club"}
            })
        )
        .await,
        StatusCode::NO_CONTENT
    );
    let read = |profile| {
        client
            .get(&settings)
            .header("X-Prism3D-Profile", profile)
            .send()
    };
    let body = read(ADA).await.unwrap().text().await.unwrap();
    assert!(!body.contains(key));
    let ada: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(ada["provider"], "mojeek");
    assert_eq!(ada["has_api_key"], true);
    assert!(
        ada["communities"]
            .as_array()
            .unwrap()
            .contains(&json!({"domain":"models.example", "name":"Model Club", "custom":true}))
    );
    let grace: Value = read(GRACE).await.unwrap().json().await.unwrap();
    assert_eq!(grace["provider"], Value::Null);
    assert_eq!(grace["has_api_key"], false);
    assert!(
        !grace["communities"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["custom"] == true)
    );
    let bytes: Vec<u8> = sqlx::query_scalar("select credential from discover_settings")
        .fetch_one(&postgres.pool)
        .await
        .unwrap();
    assert!(
        !bytes
            .windows(key.len())
            .any(|chunk| chunk == key.as_bytes())
    );
}

#[tokio::test]
async fn invalid_or_unselected_communities_do_not_start_a_provider_request() {
    let postgres = test_support::postgres().await;
    let (client, url) = serve(&postgres.url, Config::default()).await;
    let invalid = client
        .put(format!("{url}/settings"))
        .header("X-Prism3D-Profile", ADA)
        .json(&json!({"action":"add_community","community":{"domain":"http://127.0.0.1","name":"Local"}}))
        .send().await.unwrap();
    assert_eq!(invalid.status(), StatusCode::UNPROCESSABLE_ENTITY);
    for domains in [vec![], vec!["not-configured.example"]] {
        let invalid = client
            .post(format!("{url}/search"))
            .header("X-Prism3D-Profile", ADA)
            .json(&json!({"query":"cable clip","domains":domains}))
            .send()
            .await
            .unwrap();
        assert_eq!(invalid.status(), StatusCode::UNPROCESSABLE_ENTITY);
    }
}

#[tokio::test]
async fn independent_settings_edits_do_not_overwrite_each_other() {
    let postgres = test_support::postgres().await;
    let (client, url) = serve(&postgres.url, deployment(1)).await;
    let add = |name, domain| {
        update(
            &client,
            &url,
            json!({
                "action":"add_community","community":{"name":name,"domain":domain}
            }),
        )
    };
    let save = update(
        &client,
        &url,
        json!({
            "action":"save_provider","provider":"brave","api_key":"test-only-search-key"
        }),
    );
    let (a, b, provider) = tokio::join!(
        add("Site A", "models.example"),
        add("Site B", "prints.example"),
        save,
    );
    assert_eq!([a, b, provider], [StatusCode::NO_CONTENT; 3]);
    assert_eq!(
        add("Duplicate", "MODELS.EXAMPLE").await,
        StatusCode::CONFLICT
    );
    let settings = read(&client, &url).await;
    assert_eq!(settings["provider"], "brave");
    assert_eq!(settings["has_api_key"], true);
    assert_eq!(settings["communities"].as_array().unwrap().len(), 5);

    let (remove, add) = tokio::join!(
        update(
            &client,
            &url,
            json!({"action":"remove_community","domain":"models.example"})
        ),
        add("Site C", "another.example"),
    );
    assert_eq!([remove, add], [StatusCode::NO_CONTENT; 2]);
    let settings = read(&client, &url).await;
    assert_eq!(settings["has_api_key"], true);
    let communities = settings["communities"].as_array().unwrap();
    assert_eq!(communities.len(), 5);
    assert!(
        !communities
            .iter()
            .any(|community| community["domain"] == "models.example")
    );
    assert!(
        communities
            .iter()
            .any(|community| community["domain"] == "another.example")
    );
}

#[tokio::test]
async fn replacing_the_deployment_secret_reports_that_the_saved_key_needs_replacement() {
    let postgres = test_support::postgres().await;
    let (client, original) = serve(&postgres.url, deployment(1)).await;
    let save = json!({"action":"save_provider","provider":"brave","api_key":"fixture-only-key"});
    assert_eq!(
        update(&client, &original, save.clone()).await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        read(&client, &original).await["key_needs_replacement"],
        false
    );

    let (_, rotated) = serve(&postgres.url, deployment(2)).await;
    let settings = read(&client, &rotated).await;
    assert_eq!(settings["provider"], "brave");
    assert_eq!(settings["has_api_key"], true);
    assert_eq!(settings["key_needs_replacement"], true);
    let search = client
        .post(format!("{rotated}/search"))
        .header("X-Prism3D-Profile", ADA)
        .json(&json!({"query":"clip","domains":["printables.com"]}))
        .send()
        .await
        .unwrap();
    assert_eq!(search.status(), StatusCode::CONFLICT);
    assert_eq!(
        update(&client, &rotated, save).await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        read(&client, &rotated).await["key_needs_replacement"],
        false
    );
}

#[tokio::test]
async fn brave_reports_its_query_and_scope_limit_without_contacting_the_provider() {
    let postgres = test_support::postgres().await;
    let (client, url) = serve(&postgres.url, deployment(1)).await;
    let save = json!({"action":"save_provider","provider":"brave","api_key":"fixture-only-key"});
    assert_eq!(update(&client, &url, save).await, StatusCode::NO_CONTENT);
    let response = client
        .post(format!("{url}/search"))
        .header("X-Prism3D-Profile", ADA)
        .json(&json!({"query":"a ".repeat(80),"domains":["printables.com"]}))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        response.json::<Value>().await.unwrap(),
        json!({"code":"scope_too_long"})
    );
}
