use super::*;

async fn login_as_linked(app: &App, provider: Uuid) -> String {
    let start = fetch(format!("{}/login/start?provider={provider}", app.url), None).await;
    session_of(&finish(app, &start).await)
}

async fn access(app: &App, cookie: &str) -> Value {
    let response = fetch(format!("{}/api/session/permissions", app.url), Some(cookie)).await;
    assert_eq!(response.status(), 200);
    response.json().await.unwrap()
}

#[tokio::test]
async fn a_single_existing_profile_needs_fresh_proof_and_keeps_its_identity() {
    let db = test_support::postgres().await;
    sqlx::migrate!().run_to(42, &db.pool).await.unwrap();
    let issuer = start_issuer().await;
    let profile = link(&db.pool, &issuer, "user-1").await;
    let providers = common::providers(&providers_file(&issuer, false), SECRET);
    let provider = providers[0].id;
    prism3d::migrate(&db.pool).await.unwrap();
    let previous = common::linked_cookie(&db.pool, provider, profile, &issuer).await;
    let app = common::serve_with(
        &db.pool,
        Options {
            providers,
            ..Options::default()
        },
    )
    .await;
    assert_eq!(access(&app, &previous).await["role"], "member");
    let session = login_as_linked(&app, provider).await;
    assert_eq!(
        access(&app, &session).await,
        json!({"role":"admin","profile":profile,"version":1})
    );
    assert_eq!(access(&app, &previous).await, json!({"role":"guest"}));
    let repeat = login_as_linked(&app, provider).await;
    assert_eq!(access(&app, &repeat).await["version"], 1);
    assert!(
        prism3d::permissions::nominate(&db.pool, profile)
            .await
            .is_err()
    );

    // A second account at the same issuer cannot keep this session alive.
    sqlx::query("delete from profile_sign_ins where profile_id=$1 and subject='user-1'")
        .bind(profile)
        .execute(&db.pool)
        .await
        .unwrap();
    assert_eq!(access(&app, &session).await, json!({"role":"guest"}));
}

#[tokio::test]
async fn neither_an_early_login_nor_a_stale_nomination_can_choose_an_admin() {
    let db = test_support::postgres().await;
    sqlx::migrate!().run_to(42, &db.pool).await.unwrap();
    let issuer = start_issuer().await;
    let first = link(&db.pool, &issuer, "user-1").await;
    let other = link(&db.pool, "https://removed.example", "other").await;
    let providers = common::providers(&providers_file(&issuer, false), SECRET);
    let provider = providers[0].id;
    prism3d::migrate(&db.pool).await.unwrap();
    let app = common::serve_with(
        &db.pool,
        Options {
            providers,
            ..Options::default()
        },
    )
    .await;
    for nominee in [None, Some(other), Some(first)] {
        if let Some(profile) = nominee {
            prism3d::permissions::nominate(&db.pool, profile)
                .await
                .unwrap();
        }
        if nominee == Some(first) {
            common::add_profile(&db.pool, "Changed").await;
        }
        let session = login_as_linked(&app, provider).await;
        assert_eq!(access(&app, &session).await["role"], "member");
    }
    prism3d::permissions::nominate(&db.pool, first)
        .await
        .unwrap();
    let admin = login_as_linked(&app, provider).await;
    assert_eq!(access(&app, &admin).await["role"], "admin");
    let mut headers = axum::http::HeaderMap::new();
    headers.insert("cookie", admin.parse().unwrap());
    use prism3d::permissions::{Error, Grant, change};
    change(&app.state, &headers, other, 0, Grant::Admin)
        .await
        .unwrap();
    assert!(matches!(
        change(&app.state, &headers, first, 1, Grant::Suspended).await,
        Err(Error::LastAdmin)
    ));
}
