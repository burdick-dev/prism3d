//! Exercise the deployment switches and upgrades through the real Projects server.

use project_service::{Config, start_configured};
use reqwest::{Client, StatusCode};
use serde_json::{Value, json};

const ADA: &str = "d4464fe5-f670-41c5-a3a0-becd71e938ff";
const GRACE: &str = "2abb7249-545c-4439-ac38-707b6a932f1c";

struct Discover {
    client: Client,
    url: String,
}

impl Discover {
    async fn start(url: &str, enabled: &str) -> Self {
        let config = Config::from_lookup(|name| (name == enabled).then(|| "true".into())).unwrap();
        let (listener, router) = start_configured(url, "127.0.0.1:0".parse().unwrap(), config)
            .await
            .unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, router).await });
        Self {
            client: Client::new(),
            url: format!("http://{address}/api/projects/discover"),
        }
    }

    async fn update(&self, body: Value) -> StatusCode {
        self.client
            .put(format!("{}/settings", self.url))
            .header("X-Prism3D-Profile", ADA)
            .json(&body)
            .send()
            .await
            .unwrap()
            .status()
    }

    async fn read(&self, profile: &str) -> Value {
        self.client
            .get(format!("{}/settings", self.url))
            .header("X-Prism3D-Profile", profile)
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap()
    }
}

#[tokio::test]
async fn a_bundled_instance_offers_keyless_search_without_exposing_disabled_services() {
    let postgres = test_support::postgres().await;
    let api = Discover::start(&postgres.url, "PROJECT_SEARXNG_ENABLED").await;
    let settings = api.read(ADA).await;
    assert_eq!(settings["credentials_available"], false);
    let providers = settings["providers"].as_array().unwrap();
    assert_eq!(
        providers.iter().map(|p| &p["id"]).collect::<Vec<_>>(),
        ["searxng", "brave", "tavily"]
    );
    assert!(providers[0]["key_url"].is_null());
    for provider in ["searxng", "serper", "mojeek"] {
        let save = json!({"action":"save_provider","provider":provider,"api_key":"invalid"});
        assert_eq!(api.update(save).await, StatusCode::UNPROCESSABLE_ENTITY);
    }
    let save = json!({"action":"save_provider","provider":"brave","api_key":"invalid"});
    assert_eq!(api.update(save).await, StatusCode::SERVICE_UNAVAILABLE);
}

#[tokio::test]
async fn missing_installation_and_invalid_scopes_never_start_a_search() {
    let postgres = test_support::postgres().await;
    let api = Discover::start(&postgres.url, "PROJECT_SERPER_ENABLED").await;
    let anonymous = api
        .client
        .get(format!("{}/settings", api.url))
        .send()
        .await
        .unwrap();
    assert_eq!(anonymous.status(), StatusCode::UNAUTHORIZED);
    let settings = api.read(ADA).await;
    let providers = settings["providers"].as_array().unwrap();
    assert_eq!(
        providers.iter().map(|p| &p["id"]).collect::<Vec<_>>(),
        ["brave", "tavily", "serper"]
    );
    for request in [
        json!({"query":"clip","domains":["printables.com"]}),
        json!({"provider":"searxng","query":"clip","domains":["printables.com"]}),
        json!({"provider":"mojeek","query":"clip","domains":["printables.com"]}),
        json!({"provider":"brave","query":"clip","domains":[]}),
        json!({"provider":"brave","query":"clip","domains":["not-configured.example"]}),
        json!({"provider":"brave","query":" ","domains":["printables.com"]}),
    ] {
        let response = api
            .client
            .post(format!("{}/search", api.url))
            .header("X-Prism3D-Profile", ADA)
            .json(&request)
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    }
}

#[tokio::test]
async fn independent_community_edits_do_not_overwrite_each_other_or_leak_across_profiles() {
    let postgres = test_support::postgres().await;
    let api = Discover::start(&postgres.url, "").await;
    let add = |name, domain| {
        api.update(json!({
            "action":"add_community","community":{"name":name,"domain":domain}
        }))
    };
    assert_eq!(
        add("Local", "http://127.0.0.1").await,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    let (a, b) = tokio::join!(
        add("Site A", "Models.Example"),
        add("Site B", "prints.example")
    );
    assert_eq!([a, b], [StatusCode::NO_CONTENT; 2]);
    assert_eq!(
        add("Duplicate", "MODELS.EXAMPLE").await,
        StatusCode::CONFLICT
    );
    assert_eq!(
        api.read(ADA).await["communities"].as_array().unwrap().len(),
        5
    );
    let (remove, add) = tokio::join!(
        api.update(json!({"action":"remove_community","domain":"models.example"})),
        add("Site C", "another.example"),
    );
    assert_eq!([remove, add], [StatusCode::NO_CONTENT; 2]);
    let settings = api.read(ADA).await;
    let communities = settings["communities"].as_array().unwrap();
    assert_eq!(communities.len(), 5);
    assert!(!communities.iter().any(|s| s["domain"] == "models.example"));
    assert!(communities.iter().any(|s| s["domain"] == "another.example"));
    assert!(
        !api.read(GRACE).await["communities"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s["custom"] == true)
    );
}

#[tokio::test]
async fn upgrade_preserves_brave_ciphertext_and_both_profiles_communities_but_drops_mojeek() {
    let postgres = test_support::postgres().await;
    let mut migrations = sqlx::migrate!("./migrations");
    migrations.dangerous_set_table_name("_project_migrations");
    migrations.run_to(17, &postgres.pool).await.unwrap();
    for (profile, provider, name) in [(ADA, "brave", "Ada"), (GRACE, "mojeek", "Grace")] {
        sqlx::query(
            "insert into discover_settings (profile_id,provider,credential,communities)
                     values ($1::text::uuid,$2,$3,$4)",
        )
        .bind(profile)
        .bind(provider)
        .bind(vec![42u8; 32])
        .bind(json!([{"domain":"models.example","name":name}]))
        .execute(&postgres.pool)
        .await
        .unwrap();
    }
    let api = Discover::start(&postgres.url, "").await;
    let ada = api.read(ADA).await;
    assert_eq!(ada["providers"][0]["id"], "brave");
    assert_eq!(ada["providers"][0]["has_api_key"], true);
    assert!(ada["providers"][0]["checked_at"].is_null());
    assert_eq!(ada["communities"][3]["name"], "Ada");
    let grace = api.read(GRACE).await;
    assert_eq!(grace["communities"][3]["name"], "Grace");
    assert!(
        grace["providers"]
            .as_array()
            .unwrap()
            .iter()
            .all(|p| p["has_api_key"] == false)
    );
    let credentials: Vec<(String, String, Vec<u8>)> =
        sqlx::query_as("select profile_id::text,provider,credential from discover_credentials")
            .fetch_all(&postgres.pool)
            .await
            .unwrap();
    assert_eq!(
        credentials,
        [(ADA.to_owned(), "brave".to_owned(), vec![42u8; 32])]
    );
}

#[tokio::test]
async fn upgrading_a_checked_brave_key_keeps_its_revision_and_health() {
    let postgres = test_support::postgres().await;
    let mut migrations = sqlx::migrate!("./migrations");
    migrations.dangerous_set_table_name("_project_migrations");
    migrations.run_to(18, &postgres.pool).await.unwrap();
    sqlx::query(
        "insert into discover_settings (profile_id, provider, credential, provider_revision,
             last_check_attempt, checked_at, connection_error)
         values ($1::text::uuid, 'brave', $2, 8, nextval('discover_check_attempt'),
                 to_timestamp(1735732800), 'The provider rejected the saved API key.')",
    )
    .bind(ADA)
    .bind(vec![42u8; 32])
    .execute(&postgres.pool)
    .await
    .unwrap();
    let api = Discover::start(&postgres.url, "").await;
    let settings = api.read(ADA).await;
    let brave = &settings["providers"][0];
    assert_eq!(brave["connection_revision"], "8");
    assert!(brave["checked_at"].is_null(), "no vault is installed");
    let row: (i64, i64, String) = sqlx::query_as(
        "select last_check_attempt, extract(epoch from checked_at)::bigint, connection_error
         from discover_credentials where provider = 'brave'",
    )
    .fetch_one(&postgres.pool)
    .await
    .unwrap();
    assert_eq!(
        row,
        (
            1,
            1735732800,
            "The provider rejected the saved API key.".into()
        )
    );
}
