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
async fn signing_in_as_the_only_existing_member_does_not_choose_an_admin() {
    let db = common::database().await;
    let Workshop {
        app,
        provider,
        issuer,
        ..
    } = workshop_with(&db, Options::default()).await;
    let profile = link(&db.host_pool, &issuer, "user-1").await;
    let session = login_as_linked(&app, provider).await;
    assert_eq!(
        access(&app, &session).await,
        json!({"role":"member","profile":profile,"version":0,"printer_ids":null})
    );
}

#[tokio::test]
async fn a_second_link_to_the_same_issuer_does_not_keep_the_first_links_session_alive() {
    let db = common::database().await;
    let Workshop {
        app,
        provider,
        issuer,
        ..
    } = workshop_with(&db, Options::default()).await;
    let profile = link(&db.host_pool, &issuer, "user-1").await;
    let session = login_as_linked(&app, provider).await;
    let other = linked(&app, provider, profile).await;
    assert_eq!(access(&app, &session).await["profile"], json!(profile));
    assert_eq!(access(&app, &other).await["profile"], json!(profile));

    sqlx::query("delete from profile_sign_ins where profile_id=$1 and subject='user-1'")
        .bind(profile)
        .execute(&db.host_pool)
        .await
        .unwrap();
    assert_eq!(access(&app, &session).await, json!({"role":"guest"}));
    assert_eq!(access(&app, &other).await["profile"], json!(profile));
}

#[tokio::test]
async fn a_grant_change_does_not_leave_an_admin_whose_only_provider_is_unlisted() {
    use prism3d::permissions::{Error, Grant, change};

    let db = common::database().await;
    let workshop = workshop_with(&db, Options::default()).await;
    let (first, admin) = signed_in_as(&workshop, &db.host_pool, "ada").await;
    let first = first.parse().unwrap();
    let other = link(&db.host_pool, "https://removed.example", "other").await;
    let app = &workshop.app;
    let mut headers = axum::http::HeaderMap::new();
    headers.insert("cookie", admin.parse().unwrap());
    change(&app.host, &headers, other, 0, Grant::Admin)
        .await
        .unwrap();
    assert!(matches!(
        change(&app.host, &headers, first, 0, Grant::Suspended).await,
        Err(Error::LastAdmin)
    ));
    assert_eq!(access(app, &admin).await["role"], "admin");
}
