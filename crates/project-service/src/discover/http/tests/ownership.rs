use super::*;

const OTHER_PROFILE: &str = "2abb7249-545c-4439-ac38-707b6a932f1c";

#[tokio::test]
async fn settings_and_health_are_private_to_a_profile_and_never_return_the_key() {
    let database = test_support::postgres().await;
    let api = ApiClient::new(discover_fixture(&database.pool).await);
    assert_eq!(api.save("mojeek", MOJEEK_KEY).await, StatusCode::NO_CONTENT);
    assert_eq!(
        api.update(json!({
            "action":"add_community","community":{"domain":"Models.Example","name":"Model Club"}
        }))
        .await,
        StatusCode::NO_CONTENT
    );
    let saved = api.read().await;
    assert!(!saved.to_string().contains(MOJEEK_KEY));
    assert_eq!(saved["provider"], "mojeek");
    assert_eq!(saved["has_api_key"], true);
    assert_eq!(saved["status"]["state"], "connected");
    assert!(
        saved["communities"]
            .as_array()
            .unwrap()
            .contains(&json!({"domain":"models.example","name":"Model Club","custom":true}))
    );
    let other = |method, path| {
        api.client
            .request(method, format!("{}/{path}", api.url))
            .header("X-Prism3D-Profile", OTHER_PROFILE)
    };
    let read: Value = other(Method::GET, "settings")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(read["provider"], Value::Null);
    assert_eq!(read["has_api_key"], false);
    assert!(read.get("status").is_none());
    assert!(
        !read["communities"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["custom"] == true)
    );
    let test = other(Method::POST, "test")
        .json(&json!({"provider":"mojeek"}))
        .send()
        .await
        .unwrap();
    assert_eq!(test.status(), StatusCode::CONFLICT);
    assert_eq!(api.read().await, saved);
    let bytes: Vec<u8> = sqlx::query_scalar("select credential from discover_settings")
        .fetch_one(&database.pool)
        .await
        .unwrap();
    assert!(
        !bytes
            .windows(MOJEEK_KEY.len())
            .any(|chunk| chunk == MOJEEK_KEY.as_bytes())
    );
}

#[tokio::test]
async fn independent_settings_edits_do_not_overwrite_each_other() {
    let database = test_support::postgres().await;
    let api = ApiClient::new(discover_fixture(&database.pool).await);
    let add = |name, domain| {
        api.update(json!({
            "action":"add_community","community":{"name":name,"domain":domain}
        }))
    };
    let (a, b, provider) = tokio::join!(
        add("Site A", "models.example"),
        add("Site B", "prints.example"),
        api.save("brave", SEARCH_KEY),
    );
    assert_eq!([a, b, provider], [StatusCode::NO_CONTENT; 3]);
    assert_eq!(
        add("Duplicate", "MODELS.EXAMPLE").await,
        StatusCode::CONFLICT
    );
    let settings = api.read().await;
    assert_eq!(settings["provider"], "brave");
    assert_eq!(settings["has_api_key"], true);
    assert_eq!(settings["communities"].as_array().unwrap().len(), 5);

    let (remove, add) = tokio::join!(
        api.update(json!({"action":"remove_community","domain":"models.example"})),
        add("Site C", "another.example"),
    );
    assert_eq!([remove, add], [StatusCode::NO_CONTENT; 2]);
    let settings = api.read().await;
    assert_eq!(settings["has_api_key"], true);
    let communities = settings["communities"].as_array().unwrap();
    assert_eq!(communities.len(), 5);
    assert!(!communities.iter().any(|c| c["domain"] == "models.example"));
    assert!(communities.iter().any(|c| c["domain"] == "another.example"));
}

#[tokio::test]
async fn rotating_the_deployment_secret_reports_that_the_saved_key_needs_replacement() {
    let database = test_support::postgres().await;
    let providers = provider_fixture().await;
    let original = ApiClient::new(discover_with(&database.pool, &providers, 7).await);
    assert_eq!(
        original.save("brave", SEARCH_KEY).await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(original.read().await["key_needs_replacement"], false);

    let rotated = ApiClient::new(discover_with(&database.pool, &providers, 8).await);
    let settings = rotated.read().await;
    assert_eq!(settings["provider"], "brave");
    assert_eq!(settings["has_api_key"], true);
    assert_eq!(settings["key_needs_replacement"], true);
    assert_eq!(settings["status"]["state"], "not_connected");
    assert!(settings["status"].get("checked_at").is_none());
    assert_eq!(rotated.search("clip").await, StatusCode::CONFLICT);
    assert_eq!(
        rotated.save("brave", SEARCH_KEY).await,
        StatusCode::NO_CONTENT
    );
    let recovered = rotated.read().await;
    assert_eq!(recovered["key_needs_replacement"], false);
    assert_eq!(recovered["status"]["state"], "connected");
}

#[tokio::test]
async fn brave_reports_its_query_and_scope_limit_without_contacting_the_provider() {
    let database = test_support::postgres().await;
    let api = ApiClient::new(discover_fixture(&database.pool).await);
    assert_eq!(api.save("brave", SEARCH_KEY).await, StatusCode::NO_CONTENT);
    let response = api
        .request(Method::POST, "search")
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
