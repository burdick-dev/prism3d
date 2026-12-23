use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;

#[tokio::test]
async fn defaults_are_profile_private_and_save_and_clear_never_contact_providers() {
    let db = test_support::postgres().await;
    let calls = Arc::new(AtomicUsize::new(0));
    let observed = calls.clone();
    let routes = Router::new()
        .route("/brave", get(brave))
        .route("/config", get(|| async { Json(fixture_config()) }))
        .fallback(|| async { StatusCode::INTERNAL_SERVER_ERROR })
        .layer(middleware::from_fn(
            move |request, next: middleware::Next| {
                observed.fetch_add(1, Ordering::Relaxed);
                next.run(request)
            },
        ));
    let api = ApiClient::with_providers(&db.pool, Some(fixture_vault()), routes).await;
    assert_eq!(api.save("brave", SEARCH_KEY).await, StatusCode::NO_CONTENT);
    assert_eq!(
        api.save_engines(OTHER, &["duckduckgo"]).await.status(),
        StatusCode::NO_CONTENT
    );
    let add = json!({
        "action":"add_community","community":{"name":"Model Club","domain":"models.example"}
    });
    assert_eq!(api.edit(add).await, StatusCode::NO_CONTENT);
    let original = api.settings(PROFILE).await;
    assert_eq!(original.get("default_provider"), Some(&Value::Null));
    assert_eq!(calls.load(Ordering::Relaxed), 2);

    assert_eq!(
        api.choose_default(PROFILE, Some("brave")).await,
        StatusCode::NO_CONTENT
    );
    let mut expected = original.clone();
    expected["default_provider"] = json!("brave");
    assert_eq!(api.settings(PROFILE).await, expected);
    assert_eq!(
        api.settings(OTHER).await.get("default_provider"),
        Some(&Value::Null)
    );
    assert_eq!(
        api.choose_default(OTHER, Some("searxng")).await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(api.settings(PROFILE).await, expected);
    assert_eq!(
        api.choose_default(PROFILE, None).await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(api.settings(PROFILE).await, original);
    assert_eq!(api.settings(OTHER).await["default_provider"], "searxng");
    assert_eq!(calls.load(Ordering::Relaxed), 2);
}

#[tokio::test]
async fn invalid_or_unconfigured_assignments_leave_the_existing_preference_alone() {
    let db = test_support::postgres().await;
    let api = ApiClient::start(&db.pool, Some(fixture_vault())).await;
    api.choose_duckduckgo().await;
    assert_eq!(
        api.choose_default(PROFILE, Some("searxng")).await,
        StatusCode::NO_CONTENT
    );
    for provider in ["mojeek", "brave", "tavily", "serper"] {
        assert_eq!(
            api.choose_default(PROFILE, Some(provider)).await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{provider}"
        );
    }
    assert_eq!(
        api.edit(json!({"action":"set_default_provider"})).await,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(
        api.choose_default(OTHER, Some("searxng")).await,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(
        api.save_engines(PROFILE, &[]).await.status(),
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        api.choose_default(PROFILE, Some("searxng")).await,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(api.settings(PROFILE).await["default_provider"], "searxng");
}

#[tokio::test]
async fn a_hosted_default_needs_a_usable_stored_key_but_survives_its_removal() {
    let db = test_support::postgres().await;
    let api = ApiClient::with_brave(&db.pool).await;
    assert_eq!(
        api.choose_default(PROFILE, Some("brave")).await,
        StatusCode::NO_CONTENT
    );
    let missing_vault = ApiClient::start(&db.pool, None).await;
    let rotated_vault = ApiClient::start(&db.pool, Some(fixture_vault())).await;
    for restart in [missing_vault, rotated_vault] {
        assert_eq!(restart.settings(PROFILE).await["default_provider"], "brave");
        assert_eq!(
            restart.choose_default(PROFILE, Some("brave")).await,
            StatusCode::UNPROCESSABLE_ENTITY
        );
    }
    assert_eq!(api.remove(&api.brave().await).await, StatusCode::NO_CONTENT);
    let settings = api.settings(PROFILE).await;
    assert_eq!(settings["default_provider"], "brave");
    assert_eq!(settings["providers"][1]["has_api_key"], false);
    assert_eq!(
        api.choose_default(PROFILE, Some("brave")).await,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(
        api.choose_default(PROFILE, None).await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        api.settings(PROFILE).await.get("default_provider"),
        Some(&Value::Null)
    );
}
