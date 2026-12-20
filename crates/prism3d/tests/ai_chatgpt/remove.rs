//! Removing ChatGPT deletes its saved sign-in, then revokes it at OpenAI; a revocation that fails
//! keeps nothing.

use std::sync::atomic::Ordering;

use reqwest::Method;
use reqwest::StatusCode;

use crate::Workshop;
use crate::common;
use crate::settings_key;

async fn removed(workshop: &Workshop, code: &str) -> StatusCode {
    let ada = workshop.person().await;
    let pasted = workshop.approved(&ada, code).await;
    let (_, connected) = workshop.finish(&ada, &pasted).await;
    let path = format!("/providers/{}", connected["id"].as_str().expect("an id"));
    let status = workshop.send(&ada, Method::DELETE, &path, None).await.0;
    assert!(workshop.listed(&ada).await.is_empty());
    status
}

#[tokio::test]
async fn removing_chatgpt_revokes_its_sign_in() {
    let db = common::database().await;
    let workshop = Workshop::new(&db.pool, settings_key()).await;
    assert_eq!(removed(&workshop, "first").await, StatusCode::NO_CONTENT);
    assert_eq!(
        workshop.accounts.revoked(),
        vec!["refresh-first".to_string()]
    );
}

#[tokio::test]
async fn a_revocation_that_fails_still_removes_chatgpt() {
    let db = common::database().await;
    let workshop = Workshop::new(&db.pool, settings_key()).await;
    assert_eq!(removed(&workshop, "stuck").await, StatusCode::NO_CONTENT);
    workshop.accounts.elsewhere.store(true, Ordering::SeqCst);
    assert_eq!(removed(&workshop, "second").await, StatusCode::NO_CONTENT);
    assert!(workshop.accounts.revoked().is_empty());
}

#[tokio::test]
async fn a_sign_in_this_server_cannot_open_is_removed_without_revoking() {
    let db = common::database().await;
    let workshop = Workshop::new(&db.pool, settings_key()).await;
    let ada = workshop.person().await;
    let pasted = workshop.approved(&ada, "first").await;
    let (_, connected) = workshop.finish(&ada, &pasted).await;
    let keyless = Workshop::new(&db.pool, None).await;
    let path = format!("/providers/{}", connected["id"].as_str().expect("an id"));
    let status = keyless.send(&ada, Method::DELETE, &path, None).await.0;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert!(keyless.accounts.revoked().is_empty());
}
