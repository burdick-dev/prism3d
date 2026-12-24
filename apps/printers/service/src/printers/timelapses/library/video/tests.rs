use super::*;
use crate::database::query_pool;
use crate::printers::timelapses::fixtures;
use crate::test_database::Database;
use sea_query::{Expr, ExprTrait, Query};

#[tokio::test]
async fn byte_ranges_preserve_binary_bytes_and_cannot_switch_to_a_new_revision() {
    let db = Database::new().await;
    let (id, revision) = fixtures::clip(&db.pool, &[0x5a, 0x00, 0xff, 0x80, 0x5b]).await;
    let video = store::Video::find(&db.pool, id).await.unwrap().unwrap();
    let mut headers = HeaderMap::new();
    headers.insert(header::RANGE, "bytes=1-3".parse().unwrap());
    let bytes = requested_bytes(&headers, video.size).unwrap();
    assert_eq!((video.revision, video.size, &bytes), (revision, 5, &(1..4)));
    assert_eq!(
        video.chunk(&db.pool, bytes.clone()).await.unwrap(),
        Some(vec![0, 0xff, 0x80])
    );

    let stmt = Query::update()
        .table("timelapses")
        .value("revision", Uuid::new_v4())
        .value("video", b"fresh".to_vec())
        .and_where(Expr::col("id").eq(id))
        .take();
    query_pool!(&db.pool, stmt, query_with, execute).unwrap();
    assert_eq!(video.chunk(&db.pool, bytes).await.unwrap(), None);
}
