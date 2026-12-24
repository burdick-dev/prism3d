use super::*;
use crate::{database::query_pool, test_database::Database};
use chrono::{DateTime, Utc};
use sea_query::{Expr, ExprTrait, Query};

async fn fixture(pool: &Pool) -> Create {
    let printer_id = Uuid::new_v4();
    let revision = std::array::from_fn(|_| Uuid::new_v4());
    let [connection, camera, still, webcam] = revision;
    let query = Query::insert()
        .into_table("printers")
        .columns([
            "id",
            "name",
            "address",
            "connection_revision",
            "camera_revision",
            "still_revision",
            "webcam_revision",
        ])
        .values_panic([
            Expr::val(printer_id),
            Expr::val("Bench"),
            Expr::val("printer.invalid"),
            Expr::val(connection),
            Expr::val(camera),
            Expr::val(still),
            Expr::val(webcam),
        ])
        .take();
    query_pool!(pool, query, query_with, execute).unwrap();
    Create {
        printer_id,
        revision,
        label: " Bench view ".into(),
        fields: vec!["status".into(), "name".into()],
        video: true,
        lifetime_hours: 24,
    }
}

async fn issue(pool: &Pool, input: &Create, secret: &str) -> (Uuid, bool) {
    let id = Uuid::new_v4();
    let mut tx = pool.begin().await.unwrap();
    let saved = store::insert(
        &mut tx,
        id,
        input,
        input.video.then_some(input.revision[1]),
        &token_hash(secret),
        input.video.then_some(&[12_u8; 32][..]),
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    (id, saved)
}

async fn rejected(pool: &Pool, secret: &str) {
    assert!(matches!(
        lookup(pool, secret).await,
        Err(ApiError::Status(StatusCode::UNAUTHORIZED))
    ));
}

#[tokio::test]
async fn any_changed_binding_revision_prevents_issuing_an_overlay_grant() {
    let db = Database::new().await;
    let mut input = fixture(&db.pool).await;
    let original = input.revision;
    for (index, revision) in original.into_iter().enumerate() {
        input.revision[index] = Uuid::new_v4();
        assert!(!issue(&db.pool, &input, "stale").await.1);
        input.revision[index] = revision;
    }
    assert!(store::list(&db.pool).await.unwrap().is_empty());
}

#[tokio::test]
async fn changing_the_camera_invalidates_video_but_not_a_data_only_grant() {
    let db = Database::new().await;
    let pool = &db.pool;
    let mut input = fixture(pool).await;
    let (video, saved) = issue(pool, &input, "video").await;
    assert!(saved);
    let grant = lookup(pool, "video").await.unwrap();
    assert_eq!(grant.id, video);
    assert_eq!(grant.printer_id, input.printer_id);
    assert_eq!(grant.fields, ["status", "name"]);
    assert_eq!(grant.video_key.as_deref(), Some(&[12; 32][..]));

    input.video = false;
    let (data, saved) = issue(pool, &input, "data").await;
    assert!(saved);
    let query = Query::update()
        .table("printers")
        .value("camera_revision", Uuid::new_v4())
        .and_where(Expr::col("id").eq(input.printer_id))
        .take();
    query_pool!(pool, query, query_with, execute).unwrap();

    rejected(pool, "video").await;
    let grant = lookup(pool, "data").await.unwrap();
    assert_eq!(grant.id, data);
    assert_eq!(grant.video_key, None);
    let list = store::list(pool).await.unwrap();
    assert_eq!(list.len(), 2);
    let old = list.iter().find(|entry| entry.id == video).unwrap();
    assert_eq!(old.label, "Bench view");
    assert_eq!(old.fields, ["status", "name"]);
    assert!(old.video && old.revoked);
    let current = list.iter().find(|entry| entry.id == data).unwrap();
    assert!(!current.video && !current.revoked);
}

#[tokio::test]
async fn expired_and_revoked_grants_cannot_be_used() {
    let db = Database::new().await;
    let pool = &db.pool;
    let input = fixture(pool).await;
    let (expired, saved) = issue(pool, &input, "expired").await;
    assert!(saved);
    let (revoked, saved) = issue(pool, &input, "revoked").await;
    assert!(saved);
    assert_eq!(lookup(pool, "expired").await.unwrap().id, expired);
    assert_eq!(lookup(pool, "revoked").await.unwrap().id, revoked);
    let expired_at = DateTime::<Utc>::from_timestamp_micros(1_704_067_200_123_456).unwrap();
    let query = Query::update()
        .table("overlay_tokens")
        .value("expires_at", expired_at)
        .and_where(Expr::col("id").eq(expired))
        .take();
    query_pool!(pool, query, query_with, execute).unwrap();
    let mut tx = pool.begin().await.unwrap();
    assert!(store::revoke(&mut tx, revoked).await.unwrap());
    tx.commit().await.unwrap();
    rejected(pool, "expired").await;
    rejected(pool, "revoked").await;
    let list = store::list(pool).await.unwrap();
    let old = list.iter().find(|entry| entry.id == expired).unwrap();
    assert_eq!(old.expires_at, 1_704_067_200.123_456);
    assert!(!old.revoked, "expiration does not mark a grant revoked");
    let disabled = list.iter().find(|entry| entry.id == revoked).unwrap();
    assert!(disabled.revoked);
}
