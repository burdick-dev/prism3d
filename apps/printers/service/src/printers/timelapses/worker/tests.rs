use super::*;
use crate::database::query_pool;
use crate::printers::timelapses::fixtures;
use crate::test_database::Database;
use sea_query::{Asterisk, Expr, ExprTrait, Func, Query};

const BROKEN_VIDEO: &[u8] = b"not a video";

#[cfg(any(target_os = "linux", target_os = "macos"))]
mod managed;

#[tokio::test]
async fn a_render_claim_cannot_follow_a_same_length_replacement_between_chunks() {
    use prism3d_contracts::storage::objects_v1::StorageError;

    let db = Database::new().await;
    let bytes = vec![0x51; 512 * 1024 + 7];
    let (clip, revision) = fixtures::clip(&db.pool, &bytes).await;
    let render = fixtures::render(&db.pool, clip, "queued", 0, None).await;
    let (_, video) = store::begin_render(&db.pool, clip, render)
        .await
        .unwrap()
        .unwrap();
    let video = video.unwrap();
    assert_eq!(video.revision, revision);
    let range = 0..video.size;
    let mut reader = video.open(db.pool.clone(), None, range).await.unwrap();
    let first = reader.next().await.unwrap().unwrap();
    assert_eq!(first.len(), 512 * 1024);
    assert!(first == bytes[..first.len()]);

    let update = Query::update()
        .table("timelapses")
        .value("revision", Uuid::new_v4())
        .value("video", vec![0x62_u8; bytes.len()])
        .and_where(Expr::col("id").eq(clip))
        .take();
    query_pool!(&db.pool, update, query_with, execute).unwrap();
    assert_eq!(reader.next().await, Err(StorageError::Conflict));
}

#[tokio::test]
async fn an_edit_for_a_different_clip_cannot_claim_the_render() {
    let (db, clip, _) = saved_clip().await;
    let (other, _) = fixtures::clip(&db.pool, BROKEN_VIDEO).await;
    let render = fixtures::render(&db.pool, clip, "queued", 0, None).await;
    edit(&db.pool, other, render, None).await.unwrap();
    let query = Query::select()
        .columns(["clip_id", "state"])
        .from("timelapse_renders")
        .and_where(Expr::col("id").eq(render))
        .take();
    let row: (Uuid, String) = query_pool!(&db.pool, query, query_as_with, fetch_one).unwrap();
    assert_eq!(row, (clip, "queued".into()));
}

async fn saved_clip() -> (Database, Uuid, Uuid) {
    let db = Database::new().await;
    let (clip, revision) = fixtures::clip(&db.pool, BROKEN_VIDEO).await;
    (db, clip, revision)
}

#[tokio::test]
async fn timelapse_worker_resumes_a_running_edit_but_preserves_an_unreadable_original() {
    let (db, clip, revision) = saved_clip().await;
    fixtures::render(&db.pool, clip, "running", 64, Some(&[1, 2])).await;

    let sessions = Sessions::new(Duration::from_secs(1));
    assert!(next(&db.pool, &sessions, None).await.unwrap());
    let stmt = Query::select()
        .columns(["state", "progress", "music"])
        .from("timelapse_renders")
        .and_where(Expr::col("clip_id").eq(clip))
        .take();
    let state: (String, i32, Option<Vec<u8>>) =
        query_pool!(&db.pool, stmt, query_as_with, fetch_one).unwrap();
    assert_eq!(state, ("failed".into(), 0, None));
    assert!(!next(&db.pool, &sessions, None).await.unwrap());
    assert_original(&db.pool, clip, revision).await;
}

#[tokio::test]
async fn timelapse_worker_does_not_restart_an_edit_canceled_after_selection() {
    let (db, clip, revision) = saved_clip().await;
    let render = fixtures::render(&db.pool, clip, "queued", 0, None).await;
    let stmt = Query::delete()
        .from_table("timelapse_renders")
        .and_where(Expr::col("id").eq(render))
        .take();
    query_pool!(&db.pool, stmt, query_with, execute).unwrap();

    edit(&db.pool, clip, render, None).await.unwrap();
    let stmt = Query::select()
        .expr(Func::count(Expr::col(Asterisk)))
        .from("timelapse_renders")
        .take();
    let renders: i64 = query_pool!(&db.pool, stmt, query_scalar_with, fetch_one).unwrap();
    assert_eq!(renders, 0);
    assert_original(&db.pool, clip, revision).await;
}

async fn assert_original(pool: &Pool, clip: Uuid, revision: Uuid) {
    let stmt = Query::select()
        .columns(["revision", "kind", "video"])
        .from("timelapses")
        .and_where(Expr::col("id").eq(clip))
        .take();
    let original: (Uuid, String, Vec<u8>) =
        query_pool!(pool, stmt, query_as_with, fetch_one).unwrap();
    assert_eq!(original, (revision, "layers".into(), BROKEN_VIDEO.to_vec()));
    let stmt = Query::select()
        .expr(Func::count(Expr::col(Asterisk)))
        .from("timelapses")
        .take();
    let clips: i64 = query_pool!(pool, stmt, query_scalar_with, fetch_one).unwrap();
    assert_eq!(clips, 1);
}
