use std::net::SocketAddr;

use project_service::Config;
use project_service::start_configured;
use reqwest::Client;
use reqwest::StatusCode;
use serde_json::json;

const ADA: &str = "d4464fe5-f670-41c5-a3a0-becd71e938ff";

async fn serve(url: &str) -> (Client, String) {
    let bind: SocketAddr = "127.0.0.1:0".parse().unwrap();
    let (listener, router) = start_configured(url, bind, Config::default())
        .await
        .expect("start");
    let address = listener.local_addr().expect("address");
    tokio::spawn(async move { axum::serve(listener, router).await });
    (
        Client::new(),
        format!("http://{address}/api/projects/discover"),
    )
}

#[tokio::test]
async fn discover_settings_require_a_profile() {
    let postgres = test_support::postgres().await;
    let (client, url) = serve(&postgres.url).await;
    let anonymous = client.get(format!("{url}/settings")).send().await.unwrap();
    assert_eq!(anonymous.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn invalid_or_unselected_communities_do_not_start_a_provider_request() {
    let postgres = test_support::postgres().await;
    let (client, url) = serve(&postgres.url).await;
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
