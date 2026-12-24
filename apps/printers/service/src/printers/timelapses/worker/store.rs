use futures::stream::BoxStream;
use sea_query::{Expr, ExprTrait, Order, Query, TableRef, UnionType};
use sqlx::types::Json;
use uuid::Uuid;

use crate::database::{Engine, Pool, query_pool};
use crate::printers::bambu::timelapse::Recording;

#[derive(sqlx::FromRow)]
pub(super) struct Pending {
    pub id: Uuid,
    pub render: Option<Uuid>,
}

#[derive(sqlx::FromRow)]
pub(super) struct Capture {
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
    pub video: Vec<u8>,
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
        .columns(["kind", "printer_id", "rotation", "layers", "selected_file"])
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

pub(super) async fn begin_render(pool: &Pool, id: Uuid) -> sqlx::Result<Option<Render>> {
    const RENDER: &str = "timelapse_renders";
    let mut stmt = Query::update()
        .table(RENDER)
        .value("state", "running")
        .value("progress", 0)
        .and_where(Expr::col((RENDER, "id")).eq(id))
        .and_where(Expr::col((RENDER, "state")).is_in(["queued", "running"]))
        .take();
    let video = match pool.engine() {
        Engine::Postgres => {
            stmt.from(TableRef::from("timelapses").alias("t"))
                .and_where(Expr::col(("t", "id")).equals((RENDER, "clip_id")));
            Expr::col(("t", "video"))
        }
        // SQLite RETURNING can't see tables in UPDATE FROM. The FK guarantees
        // the clip exists; read its bytes in the same statement as the claim.
        Engine::Sqlite => Expr::cust_with_expr(
            "? AS video",
            Expr::from(
                Query::select()
                    .column("video")
                    .from("timelapses")
                    .and_where(Expr::col(("timelapses", "id")).equals((RENDER, "clip_id")))
                    .take(),
            ),
        ),
    };
    let spec = [
        "start_seconds",
        "end_seconds",
        "speed",
        "volume",
        "music",
        "replace_original",
    ];
    stmt.returning(Query::returning().exprs(spec.map(Expr::col).into_iter().chain([video])));
    query_pool!(pool, stmt, query_as_with, fetch_optional)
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
