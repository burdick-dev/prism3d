use super::*;
use crate::database::query_pool;
use crate::printers::timelapses::fixtures;
use crate::test_database::Database;
use sea_query::{Expr, ExprTrait, Query};

#[tokio::test]
async fn a_selected_clip_cannot_serve_bytes_past_its_end() {
    let db = Database::new().await;
    let (id, _) = fixtures::clip(&db.pool, b"clip").await;
    let video = Video::find(&db.pool, id).await.unwrap().unwrap();
    assert!(matches!(
        video.open(db.pool, None, 3..5).await,
        Err(StorageError::InvalidRange)
    ));
}

#[tokio::test]
async fn losing_the_database_before_a_small_read_is_not_a_successful_empty_response() {
    let db = Database::new().await;
    let (id, _) = fixtures::clip(&db.pool, b"clip").await;
    let video = Video::find(&db.pool, id).await.unwrap().unwrap();
    let reader = video.open(db.pool.clone(), None, 0..4).await.unwrap();
    db.pool.close().await;
    assert!(matches!(
        video_body(reader, 4).await,
        Err(ApiError::Unavailable("clip_unavailable"))
    ));
}

#[tokio::test]
async fn byte_ranges_preserve_binary_bytes_and_cannot_switch_to_a_new_revision() {
    let db = Database::new().await;
    let (id, revision) = fixtures::clip(&db.pool, &[0x5a, 0x00, 0xff, 0x80, 0x5b]).await;
    let video = Video::find(&db.pool, id).await.unwrap().unwrap();
    let mut headers = HeaderMap::new();
    headers.insert(header::RANGE, "bytes=1-3".parse().unwrap());
    let bytes = requested_bytes(&headers, video.size).unwrap();
    assert_eq!((video.revision, video.size, &bytes), (revision, 5, &(1..4)));
    let mut reader = video
        .open(db.pool.clone(), None, bytes.clone())
        .await
        .unwrap();
    assert_eq!(reader.next().await.unwrap(), Some(vec![0, 0xff, 0x80]));
    assert_eq!(reader.next().await.unwrap(), None);
    let selected = Video::find(&db.pool, id).await.unwrap().unwrap();
    let stale = selected.open(db.pool.clone(), None, bytes).await.unwrap();

    let stmt = Query::update()
        .table("timelapses")
        .value("revision", Uuid::new_v4())
        .value("video", b"fresh".to_vec())
        .and_where(Expr::col("id").eq(id))
        .take();
    query_pool!(&db.pool, stmt, query_with, execute).unwrap();
    assert!(matches!(
        video_body(stale, 3).await,
        Err(ApiError::Conflict("clip_changed"))
    ));
}
