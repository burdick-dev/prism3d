use futures::stream::BoxStream;
use sea_query::{Expr, ExprTrait, Order, Query, TableRef, UnionType};
use sqlx::types::Json;
use uuid::Uuid;

use super::super::media::Video;
use crate::database::{Pool, query_pool, query_tx};
use crate::printers::bambu::timelapse::Recording;

#[derive(sqlx::FromRow)]
pub(super) struct Pending {
    pub id: Uuid,
    pub render: Option<Uuid>,
}

#[derive(sqlx::FromRow)]
pub(super) struct Capture {
    pub revision: Uuid,
    pub kind: String,
    pub printer_id: Uuid,
    pub rotation: i16,
    pub layers: Option<i32>,
    pub selected_file: Option<Json<Recording>>,
}

#[derive(sqlx::FromRow)]
pub(super) struct Render {
    pub start_seconds: f64,
    pub end_seconds: f64,
    pub speed: f64,
    pub volume: i32,
    pub music: Option<Vec<u8>>,
    pub replace_original: bool,
}

pub(super) async fn queue_closed_captures(pool: &Pool) -> sqlx::Result<()> {
    let stmt = Query::update()
        .table(TableRef::from("timelapses").alias("t"))
        .value("state", "processing")
        .from(TableRef::from("jobs").alias("j"))
        .and_where(Expr::col(("j", "id")).equals(("t", "job_id")))
        .and_where(Expr::col(("t", "kind")).eq("layers"))
        .and_where(Expr::col(("t", "state")).eq("capturing"))
        .and_where(Expr::col(("j", "ended_at")).is_not_null())
        .take();
    query_pool!(pool, stmt, query_with, execute)?;
    Ok(())
}

pub(super) async fn next(pool: &Pool) -> sqlx::Result<Option<Pending>> {
    let renders = Query::select()
        .columns(["clip_id", "id", "created_at"])
        .from("timelapse_renders")
        .and_where(Expr::col("state").is_in(["queued", "running"]))
        .take();
    let candidates = Query::select()
        .column("id")
        .expr_as(Expr::val(None::<Uuid>), "render")
        .expr_as(Expr::col("available_at"), "queued")
        .from("timelapses")
        .and_where(Expr::col("state").eq("processing"))
        .union(UnionType::All, renders)
        .take();
    let stmt = Query::select()
        .columns(["id", "render"])
        .from_subquery(candidates, "candidates")
        .order_by("queued", Order::Asc)
        .limit(1)
        .take();
    query_pool!(pool, stmt, query_as_with, fetch_optional)
}

pub(super) async fn capture(pool: &Pool, id: Uuid) -> sqlx::Result<Capture> {
    let stmt = Query::select()
        .columns([
            "revision",
            "kind",
            "printer_id",
            "rotation",
            "layers",
            "selected_file",
        ])
        .from("timelapses")
        .and_where(Expr::col("id").eq(id))
        .take();
    query_pool!(pool, stmt, query_as_with, fetch_one)
}

pub(super) fn frames(pool: &Pool, id: Uuid) -> BoxStream<'_, sqlx::Result<Vec<u8>>> {
    let stmt = Query::select()
        .column("jpeg")
        .from("timelapse_frames")
        .and_where(Expr::col("clip_id").eq(id))
        .order_by("layer", Order::Asc)
        .take();
    query_pool!(pool, stmt, query_scalar_with, fetch)
}

/// Claim only the selected edit. Read its source descriptor in the same
/// transaction, then release the writer before fetching any video bytes.
pub(super) async fn begin_render(
    pool: &Pool,
    clip: Uuid,
    id: Uuid,
) -> sqlx::Result<Option<(Render, Option<Video>)>> {
    let mut tx = pool.begin().await?;
    let stmt = Query::update()
        .table("timelapse_renders")
        .value("state", "running")
        .value("progress", 0)
        .and_where(Expr::col("id").eq(id))
        .and_where(Expr::col("clip_id").eq(clip))
        .and_where(Expr::col("state").is_in(["queued", "running"]))
        .returning(Query::returning().columns([
            "start_seconds",
            "end_seconds",
            "speed",
            "volume",
            "music",
            "replace_original",
        ]))
        .take();
    let Some(render) = query_tx!(&mut tx, stmt, query_as_with, fetch_optional)? else {
        return Ok(None);
    };
    let video = Video::find(&mut tx, clip).await?;
    tx.commit().await?;
    Ok(Some((render, video)))
}

pub(super) async fn progress(pool: &Pool, id: Uuid, percent: i32) -> sqlx::Result<bool> {
    let stmt = Query::update()
        .table("timelapse_renders")
        .value("progress", percent)
        .and_where(Expr::col("id").eq(id))
        .and_where(Expr::col("state").eq("running"))
        .take();
    let result = query_pool!(pool, stmt, query_with, execute)?;
    Ok(result.rows_affected() != 0)
}
