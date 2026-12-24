//! Keep the library projection separate from the worker's private inputs and video.
use sea_query::{
    CaseStatement, Expr, ExprTrait, Func, JoinType, LockType, Order, PostgresQueryBuilder, Query,
    extension::postgres::{PgExpr, PgFunc},
};
use sea_query_sqlx::SqlxBinder;
use sqlx::{AssertSqlSafe, PgConnection, PgPool, PgTransaction};
use uuid::Uuid;

use super::Library;
use crate::printers::Protocol;

pub(super) async fn library(pool: &PgPool) -> sqlx::Result<Library> {
    let (sql, args) = Query::select()
        .columns(["id", "name"])
        .expr_as(Expr::col("protocol").eq(Protocol::Bambu.as_str()), "bambu")
        .expr_as(Expr::col("timelapse_mode"), "mode")
        .from("printers")
        .and_where(Expr::col("address").is_not_null())
        .order_by("name", Order::Asc)
        .order_by("id", Order::Asc)
        .build_sqlx(PostgresQueryBuilder);
    let printers = sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_all(pool)
        .await?;
    let (sql, args) = Query::select()
        .columns(
            [
                "id",
                "revision",
                "incomplete",
                "printer_id",
                "printer_name",
                "name",
                "kind",
                "layers",
                "duration",
                "state",
                "error",
            ]
            .map(|column| ("t", column)),
        )
        .expr_as(
            Func::cast_as(
                super::super::epoch(Expr::col(("t", "created_at"))),
                "float8",
            ),
            "created_at",
        )
        .expr_as(review_choices(), "choices")
        .expr_as(render_status(), "render")
        .from_as("timelapses", "t")
        .join_as(
            JoinType::LeftJoin,
            "timelapse_renders",
            "r",
            Expr::col(("r", "clip_id")).equals(("t", "id")),
        )
        .order_by(("t", "created_at"), Order::Desc)
        .order_by(("t", "id"), Order::Desc)
        .build_sqlx(PostgresQueryBuilder);
    let clips = sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_all(pool)
        .await?;
    Ok(Library { printers, clips })
}

fn review_choices() -> Expr {
    // ARRAY(subquery) keeps the empty result a jsonb[] rather than a SQL NULL.
    let choices = Query::select()
        .expr(Func::cust("jsonb_build_object").args([
            Expr::val("id"),
            Expr::col("choice").cast_json_field("id"),
            Expr::val("name"),
            Expr::col("choice").cast_json_field("name"),
        ]))
        .from_function(
            Func::cust("jsonb_array_elements").arg(Expr::col(("t", "choices"))),
            "choice",
        )
        .and_where(Expr::col(("t", "state")).eq("review"))
        .take();
    Expr::cust_with_expr("ARRAY $1", Expr::from(choices))
}

fn render_status() -> CaseStatement {
    CaseStatement::new().case(
        Expr::col(("r", "id")).is_not_null(),
        Func::cust("jsonb_build_object").args(
            ["id", "progress", "state", "error"]
                .into_iter()
                .flat_map(|column| [Expr::val(column), Expr::col(("r", column))]),
        ),
    )
}

pub(super) async fn lock_printers(
    db: &mut PgConnection,
    ids: &[Uuid],
) -> sqlx::Result<Vec<(Uuid, bool, String)>> {
    let (sql, args) = Query::select()
        .column("id")
        .expr(Expr::col("protocol").eq(Protocol::Bambu.as_str()))
        .column("timelapse_mode")
        .from("printers")
        .and_where(Expr::col("id").eq(PgFunc::any(Expr::val(ids.to_vec()))))
        .and_where(Expr::col("address").is_not_null())
        .order_by("id", Order::Asc)
        .lock(LockType::Update)
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_all(db)
        .await
}

pub(super) async fn save(
    db: &mut PgConnection,
    ids: &[Uuid],
    modes: &[String],
) -> sqlx::Result<()> {
    // PostgreSQL's multi-array unnest pairs each locked printer with its mode
    // in one update, without a parameter or a new statement per printer.
    // ast-grep-ignore: owner-handwritten-query
    sqlx::query(
        "update printers p set timelapse_mode = input.mode
         from unnest($1::uuid[], $2::text[]) as input(id, mode)
         where p.id = input.id",
    )
    .bind(ids)
    .bind(modes)
    .execute(db)
    .await?;
    Ok(())
}

pub(super) enum Removal {
    Missing,
    Busy,
    Deleted,
}

pub(super) async fn remove(mut tx: PgTransaction<'_>, id: Uuid) -> sqlx::Result<Removal> {
    let (sql, args) = Query::select()
        .expr(Expr::col("state").is_in(["capturing", "processing"]))
        .from("timelapses")
        .and_where(Expr::col("id").eq(id))
        .lock(LockType::Update)
        .build_sqlx(PostgresQueryBuilder);
    let busy: Option<bool> = sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_optional(&mut *tx)
        .await?;
    let Some(busy) = busy else {
        return Ok(Removal::Missing);
    };
    // A render may have been queued while waiting for the clip lock.
    // Check in a new statement, locking even a failed render against retries.
    let (sql, args) = Query::select()
        .expr(Expr::col("state").is_in(["queued", "running"]))
        .from("timelapse_renders")
        .and_where(Expr::col("clip_id").eq(id))
        .lock(LockType::Update)
        .build_sqlx(PostgresQueryBuilder);
    let rendering: Option<bool> = sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_optional(&mut *tx)
        .await?;
    if busy || rendering == Some(true) {
        return Ok(Removal::Busy);
    }
    let (sql, args) = Query::delete()
        .from_table("timelapses")
        .and_where(Expr::col("id").eq(id))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(Removal::Deleted)
}
