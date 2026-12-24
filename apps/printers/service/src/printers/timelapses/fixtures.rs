use sea_query::{Expr, Query};
use uuid::Uuid;

use crate::database::{Pool, query_pool, query_tx};

pub(super) async fn clip(pool: &Pool, video: &[u8]) -> (Uuid, Uuid) {
    let mut tx = pool.begin().await.unwrap();
    let job = Uuid::new_v4();
    let stmt = Query::insert()
        .into_table("jobs")
        .columns(["id"])
        .values([Expr::val(job)])
        .unwrap()
        .take();
    query_tx!(&mut tx, stmt, query_with, execute).unwrap();
    let stmt = Query::insert()
        .into_table("timelapses")
        .columns([
            "job_id",
            "printer_id",
            "printer_name",
            "name",
            "kind",
            "state",
            "video",
            "duration",
        ])
        .values([
            Expr::val(job),
            Expr::val(Uuid::new_v4()),
            Expr::val("Studio"),
            Expr::val("Vase"),
            Expr::val("layers"),
            Expr::val("ready"),
            Expr::val(video.to_vec()),
            Expr::val(2.0),
        ])
        .unwrap()
        .returning(Query::returning().columns(["id", "revision"]))
        .take();
    let row = query_tx!(&mut tx, stmt, query_as_with, fetch_one).unwrap();
    tx.commit().await.unwrap();
    row
}

pub(super) async fn render(
    pool: &Pool,
    clip: Uuid,
    state: &str,
    progress: i32,
    music: Option<&[u8]>,
) -> Uuid {
    let stmt = Query::insert()
        .into_table("timelapse_renders")
        .columns(["clip_id", "state", "progress", "replace_original", "music"])
        .values([
            Expr::val(clip),
            Expr::val(state),
            Expr::val(progress),
            Expr::val(true),
            Expr::val(music.map(Vec::from)),
        ])
        .unwrap()
        .returning(Query::returning().column("id"))
        .take();
    query_pool!(pool, stmt, query_scalar_with, fetch_one).unwrap()
}
