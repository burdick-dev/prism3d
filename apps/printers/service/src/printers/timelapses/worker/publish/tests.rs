use super::*;
use crate::database::query_pool;
use crate::printers::timelapses::fixtures;
use crate::test_database::Database;
use sea_query::JoinType;

async fn fixture() -> (Database, Uuid, Uuid) {
    let db = Database::new().await;
    let (clip, revision) = fixtures::clip(&db.pool, b"original").await;
    (db, clip, revision)
}

#[tokio::test]
async fn canceled_results_cannot_replace_a_newer_render_or_the_original() {
    let (db, clip, revision) = fixture().await;
    let current = fixtures::render(&db.pool, clip, "running", 0, Some(b"audio")).await;
    let movie = Movie {
        bytes: b"discarded".to_vec(),
        duration: 2.0,
    };
    let target = |id| EditTarget {
        clip,
        id,
        revision,
        replace: true,
    };
    edit(&db.pool, None, target(Uuid::new_v4()), Ok(movie))
        .await
        .unwrap();
    let stmt = Query::select()
        .columns([("r", "state"), ("t", "video")])
        .from_as("timelapse_renders", "r")
        .join_as(
            JoinType::InnerJoin,
            "timelapses",
            "t",
            Expr::col(("t", "id")).equals(("r", "clip_id")),
        )
        .take();
    let state: (String, Vec<u8>) = query_pool!(&db.pool, stmt, query_as_with, fetch_one).unwrap();
    assert_eq!(state, ("running".into(), b"original".to_vec()));
    edit(&db.pool, None, target(current), Err("Unreadable track"))
        .await
        .unwrap();
    let stmt = Query::select()
        .columns(["state", "music", "error"])
        .from("timelapse_renders")
        .take();
    let failed: (String, Option<Vec<u8>>, Option<String>) =
        query_pool!(&db.pool, stmt, query_as_with, fetch_one).unwrap();
    assert_eq!(
        failed,
        ("failed".into(), None, Some("Unreadable track".into()))
    );
}

#[tokio::test]
async fn a_changed_native_recording_must_be_rediscovered_and_reviewed() {
    let (db, clip, revision) = fixture().await;
    let stmt = Query::update()
        .table("timelapses")
        .value("kind", "bambu")
        .value("state", "processing")
        .value("video", None::<Vec<u8>>)
        .value("confirmed_end", true)
        .value("selected_file", serde_json::json!({"name": "old.avi"}))
        .take();
    query_pool!(&db.pool, stmt, query_with, execute).unwrap();
    original(&db.pool, None, clip, revision, Err("recording_changed"))
        .await
        .unwrap();
    let stmt = Query::select()
        .column("state")
        .expr(Expr::col("selected_file").is_null())
        .column("confirmed_end")
        .from("timelapses")
        .take();
    let review: (String, bool, bool) =
        query_pool!(&db.pool, stmt, query_as_with, fetch_one).unwrap();
    assert_eq!(review, ("failed".into(), true, false));
}

#[tokio::test]
async fn a_saved_edit_copies_the_movie_without_changing_the_original() {
    let db = Database::new().await;
    let (clip, revision) = fixtures::clip(&db.pool, b"original").await;
    let render = fixtures::render(&db.pool, clip, "running", 0, None).await;
    edit(
        &db.pool,
        None,
        EditTarget {
            clip,
            id: render,
            revision,
            replace: false,
        },
        Ok(Movie {
            bytes: vec![0, 0xff, 0x80],
            duration: 1.5,
        }),
    )
    .await
    .unwrap();

    let stmt = Query::select()
        .columns(["revision", "kind", "name", "video", "duration"])
        .from("timelapses")
        .order_by("kind", sea_query::Order::Asc)
        .take();
    type Clip = (Uuid, String, String, Vec<u8>, f64);
    let clips: Vec<Clip> = query_pool!(&db.pool, stmt, query_as_with, fetch_all).unwrap();
    assert_eq!(clips.len(), 2);
    assert_ne!(clips[0].0, revision);
    assert_eq!(clips[0].1, "edited");
    assert_eq!(clips[0].2, "Vase · Edit");
    assert_eq!(clips[0].3, [0, 0xff, 0x80]);
    assert_eq!(clips[0].4, 1.5);
    assert_eq!(
        clips[1],
        (
            revision,
            "layers".into(),
            "Vase".into(),
            b"original".to_vec(),
            2.0
        )
    );
}
