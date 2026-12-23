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
        Self::configured(url, config).await
    }

    async fn configured(url: &str, config: Config) -> Self {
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
async fn community_sign_in_requires_an_installed_integration_and_a_trusted_profile() {
    let db = test_support::postgres().await;
    let server = Discover::start(&db.url, "").await;
    let base = server.url.trim_end_matches("/discover");
    let get = server
        .client
        .get(format!("{base}/community-accounts/myminifactory"));
    assert_eq!(
        get.try_clone().unwrap().send().await.unwrap().status(),
        StatusCode::UNAUTHORIZED
    );
    let response = get.header("X-Prism3D-Profile", ADA).send().await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()["cache-control"], "private, no-store");
    assert_eq!(
        response.json::<Value>().await.unwrap(),
        json!({"enabled":false,"revision":"0","checked_at":null,"status":"not_connected"})
    );
    for (site, expected) in [
        ("myminifactory", StatusCode::SERVICE_UNAVAILABLE),
        ("bambu", StatusCode::NOT_FOUND),
        ("printables", StatusCode::NOT_FOUND),
        ("thingiverse", StatusCode::NOT_FOUND),
        ("snapmaker", StatusCode::NOT_FOUND),
    ] {
        let reply = server
            .client
            .post(format!("{base}/community-accounts/{site}/connect"))
            .header("X-Prism3D-Profile", ADA)
            .header("Origin", "https://workshop.example")
            .json(&json!({"revision":"0"}))
            .send()
            .await
            .unwrap();
        assert_eq!(reply.status(), expected);
    }
    assert_eq!(server.read(ADA).await["credentials_available"], false);
}

#[tokio::test]
async fn community_consent_uses_the_registered_origin_without_needing_search_keys() {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let db = test_support::postgres().await;
    let mut key = [0; 32];
    getrandom::fill(&mut key).unwrap();
    let config = Config::from_lookup(|name| match name {
        "PROJECT_COMMUNITY_KEY" => Some(STANDARD.encode(key)),
        "PRISM3D_PUBLIC_URL" => Some("https://workshop.example/".into()),
        "PROJECT_MYMINIFACTORY_CLIENT_ID" => Some("example-client".into()),
        "PROJECT_MYMINIFACTORY_CLIENT_SECRET" => Some("fixture-only-secret".into()),
        _ => None,
    })
    .unwrap();
    let server = Discover::configured(&db.url, config).await;
    assert_eq!(server.read(ADA).await["credentials_available"], false);
    let base = server.url.trim_end_matches("/discover");
    let connect = server
        .client
        .post(format!("{base}/community-accounts/myminifactory/connect"))
        .header("X-Prism3D-Profile", ADA)
        .json(&json!({"revision":"0"}));
    let cross_site = connect
        .try_clone()
        .unwrap()
        .header("Origin", "https://other.example")
        .send()
        .await
        .unwrap();
    assert_eq!(cross_site.status(), StatusCode::FORBIDDEN);
    let reply = connect
        .header("Origin", "https://workshop.example")
        .send()
        .await
        .unwrap();
    assert_eq!(reply.status(), StatusCode::OK);
    let body = reply.text().await.unwrap();
    assert!(!body.contains("fixture-only-secret")); // allow-text-assert: the client secret must not reach the browser
    let json: Value = serde_json::from_str(&body).unwrap();
    let url = url::Url::parse(json["authorization_url"].as_str().unwrap()).unwrap();
    assert_eq!(url.host_str(), Some("auth.myminifactory.com"));
    let params = url
        .query_pairs()
        .collect::<std::collections::HashMap<_, _>>();
    assert_eq!(
        params["redirect_uri"],
        "https://workshop.example/api/projects/community-accounts/myminifactory/callback"
    );
    assert_eq!(params["response_type"], "code");
    assert_eq!(params["scope"], "basic");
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
async fn searxng_settings_require_a_trusted_profile_and_an_installed_instance() {
    let postgres = test_support::postgres().await;
    let api = Discover::start(&postgres.url, "").await;
    for method in [reqwest::Method::GET, reqwest::Method::PUT] {
        let request = api.client.request(method, format!("{}/searxng", api.url));
        let request = request.json(&json!({"engines":[]}));
        for (request, status) in [
            (request.try_clone().unwrap(), StatusCode::UNAUTHORIZED),
            (
                request.header("X-Prism3D-Profile", ADA),
                StatusCode::NOT_FOUND,
            ),
        ] {
            let reply = request.send().await.unwrap();
            assert_eq!(reply.status(), status);
            assert_eq!(reply.headers()["Cache-Control"], "private, no-store");
        }
    }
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
    let invalid =
        json!({"action":"add_community","community":{"name":"Local","domain":"http://127.0.0.1"}});
    assert_eq!(api.update(invalid).await, StatusCode::UNPROCESSABLE_ENTITY);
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
    let grace = api.read(GRACE).await;
    for (settings, owner) in [(&ada, "Ada"), (&grace, "Grace")] {
        assert!(
            settings["communities"]
                .as_array()
                .unwrap()
                .contains(&json!({"name":owner,"domain":"models.example","custom":true}))
        );
    }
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
    assert_eq!(settings.get("default_provider"), Some(&Value::Null));
    assert_eq!(brave["key_refused"], true);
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

#[tokio::test]
async fn upgrading_does_not_infer_a_default_and_disabling_searxng_keeps_the_saved_choice() {
    let postgres = test_support::postgres().await;
    let mut migrations = sqlx::migrate!("./migrations");
    migrations.dangerous_set_table_name("_project_migrations");
    migrations.run_to(25, &postgres.pool).await.unwrap();
    sqlx::query("insert into discover_searxng (profile_id, engines, revision) values ($1, $2, $3)")
        .bind(ADA.parse::<uuid::Uuid>().unwrap())
        .bind(["duckduckgo"].as_slice())
        .bind(uuid::Uuid::new_v4())
        .execute(&postgres.pool)
        .await
        .unwrap();

    let enabled = Discover::start(&postgres.url, "PROJECT_SEARXNG_ENABLED").await;
    let before = enabled.read(ADA).await;
    assert_eq!(before.get("default_provider"), Some(&Value::Null));
    assert_eq!(before["providers"][0]["key_refused"], false);
    let save = json!({"action":"set_default_provider","default_provider":"searxng"});
    assert_eq!(enabled.update(save.clone()).await, StatusCode::NO_CONTENT);
    let invalid = sqlx::query(
        "update discover_settings set default_provider = 'mojeek' where profile_id = $1",
    )
    .bind(ADA.parse::<uuid::Uuid>().unwrap())
    .execute(&postgres.pool)
    .await
    .unwrap_err();
    assert_eq!(
        invalid.as_database_error().unwrap().code().as_deref(),
        Some("23514")
    );

    let disabled = Discover::start(&postgres.url, "").await;
    let settings = disabled.read(ADA).await;
    assert_eq!(settings["default_provider"], "searxng");
    assert!(
        settings["providers"]
            .as_array()
            .unwrap()
            .iter()
            .all(|provider| provider["id"] != "searxng")
    );
    assert_eq!(
        disabled.update(save).await,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(
        disabled
            .update(json!({"action":"set_default_provider","default_provider":null}))
            .await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        disabled.read(ADA).await.get("default_provider"),
        Some(&Value::Null)
    );
}
