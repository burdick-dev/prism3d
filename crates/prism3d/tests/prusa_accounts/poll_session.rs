//! Losing the workshop login does not remove the profile or its Prusa grant.

use std::time::Duration;

use reqwest::{StatusCode, header};
use serde_json::json;

use super::{Account, Workshop, common, enrollment::draft};
use uuid::Uuid;

#[tokio::test]
async fn revoking_the_login_during_listing_stops_detail_reads() {
    revoke_during_listing(false).await;
}

#[tokio::test]
async fn a_revoked_poll_cannot_retire_a_snapshot_even_without_a_detail_read() {
    revoke_during_listing(true).await;
}

async fn setup(w: &Workshop) -> (Uuid, Account) {
    let owner = common::add_profile(&w.host_pool, "Ada").await;
    let account = w.connect(owner, "Home", "home").await;
    w.offer();
    let review = w.tested(owner, &account, json!([draft("A")])).await;
    assert_eq!(
        w.post(owner, "enroll", review).await.status(),
        StatusCode::NO_CONTENT
    );
    sqlx::query("update prusa_printers set checked_at = now() - interval '1 hour'")
        .execute(&w.pool)
        .await
        .unwrap();
    (owner, account)
}

async fn revoke_during_listing(empty_listing: bool) {
    let db = common::database().await;
    let w = Workshop::new(&db).await;
    let (owner, account) = setup(&w).await;
    let before = w.fleet(owner).await;
    assert_eq!(before.len(), 1);
    let connection = w.only_account(owner).await;
    let details = w.prusa.calls().details;
    if empty_listing {
        w.prusa
            .offer_printers(json!({"structuredContent":{"items":[],"total":0}}));
    }
    w.prusa.pause_next_listing();
    let poll = common::client()
        .post(format!("{}/poll", w.fleet_url()))
        .header(header::COOKIE, w.cookie(owner).await)
        .header(header::ORIGIN, &w.origin)
        .json(&json!({"account_id":account.id,"revision":account.revision}))
        .send();
    let (response, ()) = tokio::join!(poll, revoke_login(&w, owner));
    assert_eq!(w.prusa.calls().details, details);
    assert_eq!(response.unwrap().status(), StatusCode::UNAUTHORIZED);
    assert_eq!(w.only_account(owner).await, connection);
    assert_eq!(w.fleet(owner).await, before);
    let ready: bool = sqlx::query_scalar(
        "select check_id is null and poll_retry_at is null from prusa_accounts where id=$1",
    )
    .bind(account.id)
    .fetch_one(&db.pool)
    .await
    .unwrap();
    assert!(ready);
}

async fn revoke_login(w: &Workshop, owner: Uuid) {
    tokio::time::timeout(Duration::from_secs(4), w.prusa.waiting.notified())
        .await
        .expect("fixture received the listing");
    sqlx::query("delete from profile_sign_ins where profile_id = $1")
        .bind(owner)
        .execute(&w.host_pool)
        .await
        .unwrap();
    // Signing in again via the same issuer must not revive the old poll.
    w.cookies.lock().await.remove(&owner);
    w.cookie(owner).await;
    w.prusa.resume.notify_one();
}
