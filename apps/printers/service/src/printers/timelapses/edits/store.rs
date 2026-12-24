use sea_query::{Expr, ExprTrait, LockType, OnConflict, Query};
use uuid::Uuid;

use super::Edit;
use crate::database::{Transaction, query_tx};

/// Keep the revision and duration current through insertion, including when a
/// previous render replaces the original rather than saving a new clip.
pub(super) async fn lock_clip(
    tx: &mut Transaction<'_>,
    clip: Uuid,
) -> sqlx::Result<Option<(Uuid, bool, Option<f64>)>> {
    let stmt = Query::select()
        .column("revision")
        .expr(Expr::col("state").eq("ready"))
        .column("duration")
        .from("timelapses")
        .and_where(Expr::col("id").eq(clip))
        .lock(LockType::Update)
        .take();
    query_tx!(tx, stmt, query_as_with, fetch_optional)
}

pub(super) async fn queue(tx: &mut Transaction<'_>, clip: Uuid, edit: Edit) -> sqlx::Result<bool> {
    // A retry gets a fresh id and defaults. A stale cancel must not affect it.
    let delete = Query::delete()
        .from_table("timelapse_renders")
        .and_where(Expr::col("clip_id").eq(clip))
        .and_where(Expr::col("state").eq("failed"))
        .take();
    query_tx!(tx, delete, query_with, execute)?;
    let insert = Query::insert()
        .into_table("timelapse_renders")
        .columns([
            "clip_id",
            "state",
            "start_seconds",
            "end_seconds",
            "speed",
            "volume",
            "replace_original",
            "music",
            "created_at",
        ])
        .values([
            Expr::val(clip),
            Expr::val("queued"),
            Expr::val(edit.start),
            Expr::val(edit.end),
            Expr::val(edit.speed),
            Expr::val(edit.volume),
            Expr::val(edit.replace),
            Expr::val(edit.music.map(Vec::from)),
            tx.now(),
        ])
        .expect("each render request column has one value")
        .on_conflict(OnConflict::column("clip_id").do_nothing().to_owned())
        .take();
    let inserted = query_tx!(tx, insert, query_with, execute)?;
    Ok(inserted.rows_affected() != 0)
}

pub(super) async fn cancel(
    tx: &mut Transaction<'_>,
    clip: Uuid,
    render: Uuid,
) -> sqlx::Result<bool> {
    let stmt = Query::delete()
        .from_table("timelapse_renders")
        .and_where(Expr::col("clip_id").eq(clip))
        .and_where(Expr::col("id").eq(render))
        .and_where(Expr::col("state").is_in(["queued", "running"]))
        .take();
    let deleted = query_tx!(tx, stmt, query_with, execute)?;
    Ok(deleted.rows_affected() != 0)
}
