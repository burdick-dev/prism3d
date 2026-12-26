use super::*;
use crate::printers::timelapses::managed::tests::{Registry, link, read};
use crate::printers::timelapses::media::Video;
use publish::EditTarget;

async fn processing(pool: &Pool) -> (Uuid, Uuid) {
    let (clip, revision) = fixtures::clip(pool, b"fixture").await;
    let update = Query::update()
        .table("timelapses")
        .value("state", "processing")
        .value("video", None::<Vec<u8>>)
        .value("layers", 1)
        .and_where(Expr::col("id").eq(clip))
        .take();
    query_pool!(pool, update, query_with, execute).unwrap();
    let mut frame = Vec::new();
    jpeg_encoder::Encoder::new(&mut frame, 90)
        .encode(&[110; 48 * 32], 48, 32, jpeg_encoder::ColorType::Luma)
        .unwrap();
    let input = Query::insert()
        .into_table("timelapse_frames")
        .columns(["clip_id", "layer", "jpeg"])
        .values_panic([clip.into(), 1.into(), frame.into()])
        .take();
    query_pool!(pool, input, query_with, execute).unwrap();
    (clip, revision)
}

fn movie(bytes: &[u8]) -> Movie {
    Movie {
        bytes: bytes.to_vec(),
        duration: 2.0,
    }
}

async fn frame_count(pool: &Pool, clip: Uuid) -> i64 {
    let query = Query::select()
        .expr(Func::count(Expr::col(Asterisk)))
        .from("timelapse_frames")
        .and_where(Expr::col("clip_id").eq(clip))
        .take();
    query_pool!(pool, query, query_scalar_with, fetch_one).unwrap()
}

#[tokio::test]
async fn capacity_failure_retains_inputs_and_only_a_successful_retry_can_mark_ready() {
    let db = Database::new().await;
    let disk = Registry::new();
    let (clip, revision) = processing(&db.pool).await;
    let storage = disk.bind(&db.pool, 1).await;
    publish::original(
        &db.pool,
        Some(&storage),
        clip,
        revision,
        Ok(movie(b"exact")),
    )
    .await
    .unwrap();
    let query = Query::select()
        .column("state")
        .expr(Expr::col("error").is_not_null())
        .from("timelapses")
        .and_where(Expr::col("id").eq(clip))
        .take();
    let failed: (String, bool) = query_pool!(&db.pool, query, query_as_with, fetch_one).unwrap();
    assert_eq!(failed, ("failed".into(), true));
    assert_eq!(link(&db.pool, clip).await, (revision, None, None));
    assert_eq!(frame_count(&db.pool, clip).await, 1);
    drop(storage);
    let storage = disk.bind(&db.pool, 4096).await;
    let retry = Query::update()
        .table("timelapses")
        .value("state", "processing")
        .and_where(Expr::col("id").eq(clip))
        .take();
    query_pool!(&db.pool, retry, query_with, execute).unwrap();
    publish::original(
        &db.pool,
        Some(&storage),
        clip,
        revision,
        Ok(movie(b"exact")),
    )
    .await
    .unwrap();
    assert_eq!(read(&db.pool, &storage, clip).await, b"exact");
    assert_eq!(frame_count(&db.pool, clip).await, 0);
    let (current, inline, object) = link(&db.pool, clip).await;
    assert_eq!((current, inline), (revision, None));
    assert_ne!(object.unwrap(), clip);
}

#[tokio::test]
async fn stale_or_incomplete_capture_results_cannot_publish_or_discard_frames() {
    let db = Database::new().await;
    let disk = Registry::new();
    let (clip, revision) = processing(&db.pool).await;
    let storage = disk.bind(&db.pool, 4096).await;
    publish::original(
        &db.pool,
        Some(&storage),
        clip,
        Uuid::new_v4(),
        Ok(movie(b"stale")),
    )
    .await
    .unwrap();
    assert_eq!(link(&db.pool, clip).await, (revision, None, None));
    publish::original(&db.pool, Some(&storage), clip, revision, Ok(movie(b"")))
        .await
        .unwrap();
    assert_eq!(link(&db.pool, clip).await, (revision, None, None));
    assert_eq!(frame_count(&db.pool, clip).await, 1);
    let query = Query::select().column("state").from("timelapses").take();
    let state: String = query_pool!(&db.pool, query, query_scalar_with, fetch_one).unwrap();
    assert_eq!(state, "failed");
}

#[tokio::test]
async fn a_copy_and_a_replacement_keep_independent_objects_and_admitted_readers() {
    let db = Database::new().await;
    let disk = Registry::new();
    let storage = disk.bind(&db.pool, 12_288).await;
    let (clip, revision) = processing(&db.pool).await;
    publish::original(
        &db.pool,
        Some(&storage),
        clip,
        revision,
        Ok(movie(b"source")),
    )
    .await
    .unwrap();
    let original = link(&db.pool, clip).await;
    let mut prior = Video::find(&db.pool, clip)
        .await
        .unwrap()
        .unwrap()
        .open(db.pool.clone(), Some(&storage), 1..5)
        .await
        .unwrap();
    let copy = fixtures::render(&db.pool, clip, "running", 60, None).await;
    let target = EditTarget {
        clip,
        revision,
        id: copy,
        replace: false,
    };
    publish::edit(&db.pool, Some(&storage), target, Ok(movie(b"source")))
        .await
        .unwrap();
    let other = Query::select()
        .column("id")
        .from("timelapses")
        .and_where(Expr::col("id").ne(clip))
        .take();
    let other: Uuid = query_pool!(&db.pool, other, query_scalar_with, fetch_one).unwrap();
    let copied = link(&db.pool, other).await;
    assert_ne!(original.2.unwrap(), copied.2.unwrap());
    assert_eq!(copied.1, None);
    assert_eq!(link(&db.pool, clip).await, original);
    let id = fixtures::render(&db.pool, clip, "running", 0, None).await;
    let target = EditTarget {
        clip,
        revision,
        id,
        replace: true,
    };
    publish::edit(&db.pool, Some(&storage), target, Ok(movie(b"edited")))
        .await
        .unwrap();
    let edited = link(&db.pool, clip).await;
    assert_ne!(edited.0, revision);
    assert_eq!(edited.1, None);
    assert_ne!(edited.2, original.2);
    assert!(storage.replay(&db.pool, None).await.unwrap().is_some());
    assert!(storage.replay(&db.pool, None).await.unwrap().is_none());
    assert_eq!(prior.next().await.unwrap().unwrap(), b"ourc");
    assert_eq!(read(&db.pool, &storage, clip).await, b"edited");
    assert_eq!(read(&db.pool, &storage, other).await, b"source");
}

#[tokio::test]
async fn a_canceled_or_superseded_managed_render_cannot_overwrite_the_live_clip() {
    let db = Database::new().await;
    let disk = Registry::new();
    let storage = disk.bind(&db.pool, 12_288).await;
    let (clip, revision) = fixtures::clip(&db.pool, b"preserved").await;
    storage.migrate_inline(&db.pool).await.unwrap();
    let original = link(&db.pool, clip).await;
    let active = fixtures::render(&db.pool, clip, "running", 0, None).await;
    let stale = EditTarget {
        clip,
        revision,
        id: Uuid::new_v4(),
        replace: true,
    };
    publish::edit(&db.pool, Some(&storage), stale, Ok(movie(b"cancelled")))
        .await
        .unwrap();
    let late = EditTarget {
        clip,
        revision: Uuid::new_v4(),
        id: active,
        replace: true,
    };
    publish::edit(&db.pool, Some(&storage), late, Ok(movie(b"stale")))
        .await
        .unwrap();
    assert_eq!(link(&db.pool, clip).await, original);
    assert_eq!(read(&db.pool, &storage, clip).await, b"preserved");
    let query = Query::select()
        .columns(["id", "state"])
        .from("timelapse_renders")
        .take();
    let render: (Uuid, String) = query_pool!(&db.pool, query, query_as_with, fetch_one).unwrap();
    assert_eq!(render, (active, "failed".into()));
}

#[tokio::test]
async fn the_encoder_publishes_a_real_managed_layer_movie_without_an_inline_payload() {
    if std::process::Command::new("ffmpeg")
        .arg("-version")
        .output()
        .is_err()
    {
        return;
    }
    let db = Database::new().await;
    let disk = Registry::new();
    let storage = disk.bind(&db.pool, 1024 * 1024).await;
    let (clip, revision) = processing(&db.pool).await;
    let sessions = Sessions::new(Duration::from_secs(1));
    assert!(next(&db.pool, &sessions, Some(&storage)).await.unwrap());
    let original = link(&db.pool, clip).await;
    assert_eq!((original.0, &original.1), (revision, &None));
    let bytes = read(&db.pool, &storage, clip).await;
    assert_eq!(&bytes[4..8], b"ftyp");
    let render = fixtures::render(&db.pool, clip, "queued", 0, None).await;
    let update = Query::update()
        .table("timelapse_renders")
        .value("end_seconds", 0.04_f64)
        .and_where(Expr::col("id").eq(render))
        .take();
    query_pool!(&db.pool, update, query_with, execute).unwrap();
    assert!(next(&db.pool, &sessions, Some(&storage)).await.unwrap());
    let edited = link(&db.pool, clip).await;
    assert_ne!(edited.0, revision);
    assert_ne!(edited.2, original.2);
    assert_eq!(edited.1, None);
    assert_eq!(&read(&db.pool, &storage, clip).await[4..8], b"ftyp");
}
