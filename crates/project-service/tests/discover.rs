use std::net::SocketAddr;

use project_service::Config;
use project_service::start_configured;
use reqwest::Client;
use reqwest::StatusCode;
use serde_json::Value;
use serde_json::json;

const ADA: &str = "d4464fe5-f670-41c5-a3a0-becd71e938ff";
const GRACE: &str = "2abb7249-545c-4439-ac38-707b6a932f1c";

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
    let config = Config::from_lookup(|name| match name {
        "PROJECT_DISCOVER_KEY" => Some("AQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQE=".into()),
        _ => None,
    })
    .unwrap();
    let (client, url) = serve(&postgres.url, config).await;
    let settings = format!("{url}/settings");
    let anonymous = client.get(&settings).send().await.unwrap();
    assert_eq!(anonymous.status(), StatusCode::UNAUTHORIZED);
    let key = "test-only-search-key";
    let saved = client
        .put(&settings)
        .header("X-Prism3D-Profile", ADA)
        .json(&json!({
            "provider":"mojeek", "api_key":key,
            "custom_communities":[{"domain":"Models.Example","name":"Model Club"}]
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(saved.status(), StatusCode::NO_CONTENT);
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
        .json(&json!({"provider":null,"custom_communities":[{"domain":"http://127.0.0.1","name":"Local"}]}))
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
