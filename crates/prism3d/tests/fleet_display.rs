//! The fleet's saved default belongs to the signed-in profile, not the workshop.

mod common;

use common::add_profile;
use common::profile_cookie as session;
use common::read_profile_preference as read_preference;
use reqwest::StatusCode;
use reqwest::header;
use serde_json::json;
use uuid::Uuid;

async fn serve(db: &common::Database, provider: prism3d::Provider) -> String {
    let app = common::serve_with(
        db,
        common::Options {
            providers: vec![provider],
            ..common::Options::default()
        },
    )
    .await;
    format!("{}/api/printers/display-preference", app.url)
}

async fn assert_view(url: &str, cookie: &str, profile: Uuid, view: &str) {
    assert_eq!(
        read_preference(url, cookie).await,
        json!({ "default_view": view, "profile_scope": profile })
    );
}

#[tokio::test]
async fn a_new_profile_defaults_to_cards_without_a_machines_preference() {
    let db = common::database().await;
    let provider = common::test_provider();
    let new = add_profile(&db.host_pool, "Ada").await;
    let cookie = session(&db.host_pool, provider.id, new).await;
    let url = serve(&db, provider).await;

    assert_view(&url, &cookie, new, "cards").await;
    let preference_exists: bool = crate::machines_sql!(
        &db.pool,
        sqlx::query_scalar(
            "select exists (select 1 from machine_profile_preferences where profile_id = $1)",
        )
        .bind(new),
        fetch_one
    )
    .unwrap();
    assert!(!preference_exists);
}

#[tokio::test]
async fn a_saved_default_survives_a_new_session_and_leaves_other_profiles_unchanged() {
    let db = common::database().await;
    let provider = common::test_provider();
    let provider_id = provider.id;
    let own_profile = add_profile(&db.host_pool, "Ada").await;
    let other_profile = add_profile(&db.host_pool, "Grace").await;
    let url = serve(&db, provider.clone()).await;

    let response = common::client()
        .put(&url)
        .header(
            header::COOKIE,
            session(&db.host_pool, provider_id, own_profile).await,
        )
        .header("x-prism3d-profile", other_profile.to_string())
        .json(&json!({ "default_view": "cameras", "profile_scope": own_profile }))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::NO_CONTENT);

    let second_app = serve(&db, provider).await;
    let own_cookie = session(&db.host_pool, provider_id, own_profile).await;
    assert_view(&second_app, &own_cookie, own_profile, "cameras").await;
    assert_view(
        &second_app,
        &session(&db.host_pool, provider_id, other_profile).await,
        other_profile,
        "cards",
    )
    .await;

    sqlx::query("update sign_in_policy set required = true")
        .execute(&db.host_pool)
        .await
        .unwrap();
    let response = common::client()
        .put(&second_app)
        .header(header::COOKIE, &own_cookie)
        .json(&json!({ "default_view": "cards", "profile_scope": own_profile }))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    assert_view(&second_app, &own_cookie, own_profile, "cards").await;
}

#[tokio::test]
async fn a_write_from_before_a_profile_switch_changes_neither_profile() {
    let db = common::database().await;
    let provider = common::test_provider();
    let ada = add_profile(&db.host_pool, "Ada").await;
    let grace = add_profile(&db.host_pool, "Grace").await;
    let ada_cookie = session(&db.host_pool, provider.id, ada).await;
    let grace_cookie = session(&db.host_pool, provider.id, grace).await;
    let url = serve(&db, provider).await;

    let mut preference = read_preference(&url, &ada_cookie).await;
    assert_eq!(preference["profile_scope"], json!(ada));
    preference["default_view"] = json!("compact");
    let response = common::client()
        .put(&url)
        .header(header::COOKIE, &grace_cookie)
        .json(&preference)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::PRECONDITION_FAILED);

    assert_view(&url, &ada_cookie, ada, "cards").await;
    assert_view(&url, &grace_cookie, grace, "cards").await;
}

#[tokio::test]
async fn an_open_workshop_still_requires_a_session_for_both_methods() {
    let db = common::database().await;
    let url = serve(&db, common::test_provider()).await;
    let client = common::client();

    assert_eq!(
        client.get(&url).send().await.unwrap().status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        client
            .put(&url)
            .json(&json!({ "default_view": "compact", "profile_scope": Uuid::new_v4() }))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        client.put(&url).send().await.unwrap().status(),
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn invalid_preferences_are_rejected_without_changing_the_saved_default() {
    let db = common::database().await;
    let provider = common::test_provider();
    let profile = add_profile(&db.host_pool, "Ada").await;
    let cookie = session(&db.host_pool, provider.id, profile).await;
    let url = serve(&db, provider).await;

    for invalid in [
        json!({ "default_view": "list", "profile_scope": profile }),
        json!({ "default_view": "compact" }),
        json!({ "default_view": "compact", "profile_scope": "not a UUID" }),
    ] {
        let response = common::client()
            .put(&url)
            .header(header::COOKIE, &cookie)
            .json(&invalid)
            .send()
            .await
            .unwrap();
        assert_eq!(
            response.status(),
            StatusCode::UNPROCESSABLE_ENTITY,
            "{invalid}"
        );
    }
    assert_view(&url, &cookie, profile, "cards").await;
}

#[tokio::test]
async fn a_session_for_a_removed_profile_cannot_read_or_save_a_default() {
    let db = common::database().await;
    let provider = common::test_provider();
    let provider_id = provider.id;
    let removed = add_profile(&db.host_pool, "Ada").await;
    let remaining = add_profile(&db.host_pool, "Grace").await;
    let removed_cookie = session(&db.host_pool, provider_id, removed).await;
    let url = serve(&db, provider).await;
    sqlx::query("delete from profiles where id = $1")
        .bind(removed)
        .execute(&db.host_pool)
        .await
        .unwrap();

    let client = common::client();
    assert_eq!(
        client
            .get(&url)
            .header(header::COOKIE, &removed_cookie)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        client
            .put(&url)
            .header(header::COOKIE, &removed_cookie)
            .json(&json!({ "default_view": "compact", "profile_scope": removed }))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::UNAUTHORIZED
    );
    assert_view(
        &url,
        &session(&db.host_pool, provider_id, remaining).await,
        remaining,
        "cards",
    )
    .await;
}
