//! The fleet's saved default belongs to the signed-in profile, not the workshop.

mod common;

use reqwest::StatusCode;
use reqwest::header;
use serde_json::Value;
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

async fn serve(pool: &PgPool, provider: prism3d::Provider) -> String {
    let app = common::serve_with(
        pool,
        common::Options {
            providers: vec![provider],
            ..common::Options::default()
        },
    )
    .await;
    format!("{}/api/printers/display-preference", app.url)
}

fn session(provider: Uuid, profile: Uuid) -> String {
    let cookie = prism3d::session_cookie(common::session_key(), provider, profile);
    format!("prism3d_session={cookie}")
}

async fn assert_view(url: &str, cookie: &str, view: &str) {
    let response = common::client()
        .get(url)
        .header(header::COOKIE, cookie)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
    assert_eq!(
        response.json::<Value>().await.unwrap(),
        json!({ "default_view": view })
    );
}

#[tokio::test]
async fn both_upgraded_and_new_profiles_default_to_cards() {
    let db = test_support::postgres().await;
    let before_preference = sqlx::migrate::Migrator::with_migrations(
        sqlx::migrate!()
            .iter()
            .filter(|migration| migration.version < 33)
            .cloned()
            .collect(),
    );
    before_preference.run(&db.pool).await.unwrap();
    let provider = common::test_provider();
    let existing = common::session_cookie(&db.pool, provider.id).await;
    prism3d::migrate(&db.pool).await.unwrap();
    let new = common::session_cookie(&db.pool, provider.id).await;
    let url = serve(&db.pool, provider).await;

    assert_view(&url, &existing, "cards").await;
    assert_view(&url, &new, "cards").await;
}

#[tokio::test]
async fn a_saved_default_survives_a_new_session_and_leaves_other_profiles_unchanged() {
    let db = common::database().await;
    let provider = common::test_provider();
    let provider_id = provider.id;
    let own_profile = Uuid::new_v4();
    let other_profile = Uuid::new_v4();
    sqlx::query("insert into profiles (id, name) values ($1, 'Ada'), ($2, 'Grace')")
        .bind(own_profile)
        .bind(other_profile)
        .execute(&db.pool)
        .await
        .unwrap();
    let url = serve(&db.pool, provider.clone()).await;

    let response = common::client()
        .put(&url)
        .header(header::COOKIE, session(provider_id, own_profile))
        .header("x-prism3d-profile", other_profile.to_string())
        .json(&json!({ "default_view": "compact" }))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::NO_CONTENT);

    let second_app = serve(&db.pool, provider).await;
    assert_view(&second_app, &session(provider_id, own_profile), "compact").await;
    assert_view(&second_app, &session(provider_id, other_profile), "cards").await;

    sqlx::query("update sign_in_policy set required = true")
        .execute(&db.pool)
        .await
        .unwrap();
    let response = common::client()
        .put(&second_app)
        .header(header::COOKIE, session(provider_id, own_profile))
        .json(&json!({ "default_view": "cards" }))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    assert_view(&second_app, &session(provider_id, own_profile), "cards").await;
}

#[tokio::test]
async fn an_open_workshop_still_requires_a_session_for_both_methods() {
    let db = common::database().await;
    let url = serve(&db.pool, common::test_provider()).await;
    let client = common::client();

    assert_eq!(
        client.get(&url).send().await.unwrap().status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        client
            .put(&url)
            .json(&json!({ "default_view": "compact" }))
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
async fn invalid_views_are_rejected_without_changing_the_saved_default() {
    let db = common::database().await;
    let provider = common::test_provider();
    let cookie = common::session_cookie(&db.pool, provider.id).await;
    let url = serve(&db.pool, provider).await;

    let response = common::client()
        .put(&url)
        .header(header::COOKIE, &cookie)
        .json(&json!({ "default_view": "list" }))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_view(&url, &cookie, "cards").await;
}

#[tokio::test]
async fn a_session_for_a_removed_profile_cannot_read_or_save_a_default() {
    let db = common::database().await;
    let provider = common::test_provider();
    let removed = common::session_cookie(&db.pool, provider.id).await;
    let url = serve(&db.pool, provider.clone()).await;
    sqlx::query("delete from profiles")
        .execute(&db.pool)
        .await
        .unwrap();
    let remaining = common::session_cookie(&db.pool, provider.id).await;

    let client = common::client();
    assert_eq!(
        client
            .get(&url)
            .header(header::COOKIE, &removed)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        client
            .put(&url)
            .header(header::COOKIE, &removed)
            .json(&json!({ "default_view": "compact" }))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::UNAUTHORIZED
    );
    assert_view(&url, &remaining, "cards").await;
}
