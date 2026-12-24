use futures::Stream;
use sea_query::{Expr, ExprTrait, Order, PostgresQueryBuilder, Query, TableRef, UnionType};
use sea_query_sqlx::SqlxBinder;
use sqlx::{AssertSqlSafe, PgPool, types::Json};
use uuid::Uuid;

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

pub(super) async fn queue_closed_captures(pool: &PgPool) -> sqlx::Result<()> {
    let (sql, args) = Query::update()
        .table(TableRef::from("timelapses").alias("t"))
        .value("state", "processing")
        .from(TableRef::from("jobs").alias("j"))
        .and_where(Expr::col(("j", "id")).equals(("t", "job_id")))
        .and_where(Expr::col(("t", "kind")).eq("layers"))
        .and_where(Expr::col(("t", "state")).eq("capturing"))
        .and_where(Expr::col(("j", "ended_at")).is_not_null())
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(pool)
        .await?;
    Ok(())
}

pub(super) async fn next(pool: &PgPool) -> sqlx::Result<Option<Pending>> {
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
    let (sql, args) = Query::select()
        .columns(["id", "render"])
        .from_subquery(candidates, "candidates")
        .order_by("queued", Order::Asc)
        .limit(1)
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_optional(pool)
        .await
}

pub(super) async fn capture(pool: &PgPool, id: Uuid) -> sqlx::Result<Capture> {
    let (sql, args) = Query::select()
        .columns(["kind", "printer_id", "rotation", "layers", "selected_file"])
        .from("timelapses")
        .and_where(Expr::col("id").eq(id))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_one(pool)
        .await
}

pub(super) fn frames(pool: &PgPool, id: Uuid) -> impl Stream<Item = sqlx::Result<Vec<u8>>> + '_ {
    let (sql, args) = Query::select()
        .column("jpeg")
        .from("timelapse_frames")
        .and_where(Expr::col("clip_id").eq(id))
        .order_by("layer", Order::Asc)
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_scalar_with(AssertSqlSafe(sql), args).fetch(pool)
}

pub(super) async fn begin_render(pool: &PgPool, id: Uuid) -> sqlx::Result<Option<Render>> {
    let (sql, args) = Query::update()
        .table(TableRef::from("timelapse_renders").alias("r"))
        .value("state", "running")
        .value("progress", 0)
        .from(TableRef::from("timelapses").alias("t"))
        .and_where(Expr::col(("r", "id")).eq(id))
        .and_where(Expr::col(("t", "id")).equals(("r", "clip_id")))
        .and_where(Expr::col(("r", "state")).is_in(["queued", "running"]))
        .returning(Query::returning().columns([
            ("r", "start_seconds"),
            ("r", "end_seconds"),
            ("r", "speed"),
            ("r", "volume"),
            ("r", "music"),
            ("t", "video"),
            ("r", "replace_original"),
        ]))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_optional(pool)
        .await
}

pub(super) async fn progress(pool: &PgPool, id: Uuid, percent: i32) -> sqlx::Result<bool> {
    let (sql, args) = Query::update()
        .table("timelapse_renders")
        .value("progress", percent)
        .and_where(Expr::col("id").eq(id))
        .and_where(Expr::col("state").eq("running"))
        .build_sqlx(PostgresQueryBuilder);
    let result = sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(pool)
        .await?;
    Ok(result.rows_affected() != 0)
}
