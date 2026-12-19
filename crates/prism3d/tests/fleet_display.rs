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

async fn add_profile(pool: &PgPool, name: &str) -> Uuid {
    let profile = Uuid::new_v4();
    sqlx::query("insert into profiles (id, name) values ($1, $2)")
        .bind(profile)
        .bind(name)
        .execute(pool)
        .await
        .expect("insert test profile");
    profile
}

async fn read_preference(url: &str, cookie: &str) -> Value {
    let response = common::client()
        .get(url)
        .header(header::COOKIE, cookie)
        .send()
        .await
        .expect("read the fleet display preference");
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response
            .headers()
            .get(header::CACHE_CONTROL)
            .expect("profile preference should include Cache-Control"),
        "no-store"
    );
    response
        .json()
        .await
        .expect("fleet display preference JSON")
}

async fn assert_view(url: &str, cookie: &str, profile: Uuid, view: &str) {
    assert_eq!(
        read_preference(url, cookie).await,
        json!({ "default_view": view, "profile_scope": profile })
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
    let provider_id = provider.id;
    let existing = add_profile(&db.pool, "Ada").await;
    prism3d::migrate(&db.pool).await.unwrap();
    let new = add_profile(&db.pool, "Grace").await;
    let url = serve(&db.pool, provider).await;

    assert_view(&url, &session(provider_id, existing), existing, "cards").await;
    assert_view(&url, &session(provider_id, new), new, "cards").await;
}

#[tokio::test]
async fn a_saved_default_survives_a_new_session_and_leaves_other_profiles_unchanged() {
    let db = common::database().await;
    let provider = common::test_provider();
    let provider_id = provider.id;
    let own_profile = add_profile(&db.pool, "Ada").await;
    let other_profile = add_profile(&db.pool, "Grace").await;
    let url = serve(&db.pool, provider.clone()).await;

    let response = common::client()
        .put(&url)
        .header(header::COOKIE, session(provider_id, own_profile))
        .header("x-prism3d-profile", other_profile.to_string())
        .json(&json!({ "default_view": "compact", "profile_scope": own_profile }))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::NO_CONTENT);

    let second_app = serve(&db.pool, provider).await;
    let own_cookie = session(provider_id, own_profile);
    assert_view(&second_app, &own_cookie, own_profile, "compact").await;
    assert_view(
        &second_app,
        &session(provider_id, other_profile),
        other_profile,
        "cards",
    )
    .await;

    sqlx::query("update sign_in_policy set required = true")
        .execute(&db.pool)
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
    let ada = add_profile(&db.pool, "Ada").await;
    let grace = add_profile(&db.pool, "Grace").await;
    let ada_cookie = session(provider.id, ada);
    let grace_cookie = session(provider.id, grace);
    let url = serve(&db.pool, provider).await;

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
    let url = serve(&db.pool, common::test_provider()).await;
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
    let profile = add_profile(&db.pool, "Ada").await;
    let cookie = session(provider.id, profile);
    let url = serve(&db.pool, provider).await;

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
    let removed = add_profile(&db.pool, "Ada").await;
    let remaining = add_profile(&db.pool, "Grace").await;
    let removed_cookie = session(provider_id, removed);
    let url = serve(&db.pool, provider).await;
    sqlx::query("delete from profiles where id = $1")
        .bind(removed)
        .execute(&db.pool)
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
    assert_view(&url, &session(provider_id, remaining), remaining, "cards").await;
}
