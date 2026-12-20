//! A saved sign-in is refreshed when it is about to expire, once at a time, and one ChatGPT no
//! longer accepts asks the person to sign in again.

use reqwest::StatusCode;

use crate::Workshop;
use crate::common;
use crate::settings_key;

#[tokio::test]
async fn an_expiring_sign_in_is_refreshed_before_it_lists_models() {
    let db = common::database().await;
    let workshop = Workshop::new(&db.pool, settings_key()).await;
    let ada = workshop.person().await;
    let pasted = workshop.approved(&ada, "short").await;
    let (status, connected) = workshop.finish(&ada, &pasted).await;
    assert_eq!(status, StatusCode::CREATED);
    let before = workshop.sealed().await;

    let (one, two) = tokio::join!(
        workshop.models(&ada, &connected["id"]),
        workshop.models(&ada, &connected["id"]),
    );
    assert_eq!((one.0, two.0), (StatusCode::OK, StatusCode::OK));
    assert_eq!(workshop.accounts.refreshes(), 1);
    assert_ne!(workshop.sealed().await, before);
    let (status, _) = workshop.models(&ada, &connected["id"]).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(workshop.accounts.refreshes(), 1);
    assert_eq!(
        workshop.listed(&ada).await[0]["updated_at"],
        connected["updated_at"]
    );
}

#[tokio::test]
async fn a_sign_in_chatgpt_no_longer_accepts_asks_to_sign_in_again() {
    let db = common::database().await;
    let workshop = Workshop::new(&db.pool, settings_key()).await;
    let ada = workshop.person().await;
    let pasted = workshop.approved(&ada, "short-revoked").await;
    let (_, connected) = workshop.finish(&ada, &pasted).await;
    let (status, refused) = workshop.models(&ada, &connected["id"]).await;
    assert_eq!(status, StatusCode::BAD_GATEWAY);
    assert_eq!(refused["code"], "sign_in_again");
    assert_eq!(
        refused["error"],
        "ChatGPT no longer accepts this sign-in. Sign in again."
    );
    assert_eq!(workshop.listed(&ada).await.len(), 1);
}

#[tokio::test]
async fn a_refresh_that_fails_otherwise_keeps_the_sign_in() {
    let db = common::database().await;
    let workshop = Workshop::new(&db.pool, settings_key()).await;
    let ada = workshop.person().await;
    let pasted = workshop.approved(&ada, "short-broken").await;
    let (_, connected) = workshop.finish(&ada, &pasted).await;
    let before = workshop.sealed().await;
    let (status, refused) = workshop.models(&ada, &connected["id"]).await;
    assert_eq!(status, StatusCode::BAD_GATEWAY);
    assert_eq!(refused["code"], "provider_error");
    assert_eq!(workshop.sealed().await, before);
}
