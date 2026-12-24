//! The job journal reads used to rejoin or recognize a previously observed job.

use sea_query::{
    CaseStatement, Expr, ExprTrait, Func, JoinType, Order, PostgresQueryBuilder, Query,
    SelectStatement,
};
use sea_query_sqlx::SqlxBinder;
use sqlx::{AssertSqlSafe, PgPool};
use uuid::Uuid;

use super::{Noted, Open, print_threshold};
use crate::postgres::is_not_distinct_from;

fn awaiting_flow() -> Expr {
    is_not_distinct_from(
        Expr::col(("j", "recording_threshold")),
        print_threshold("first_flow"),
    )
    .and(Expr::col(("j", "recorded_at")).is_null())
}

fn jobs_with_printer() -> SelectStatement {
    Query::select()
        .from_as("jobs", "j")
        .join_as(
            JoinType::InnerJoin,
            "printers",
            "p",
            Expr::col(("p", "id")).equals(("j", "printer_id")),
        )
        .take()
}

pub(super) fn latest_event(job: Expr, kinds: &[&str]) -> SelectStatement {
    Query::select()
        .from("job_events")
        .and_where(Expr::col("job_id").eq(job))
        .and_where(Expr::col("kind").is_in(kinds.iter().copied()))
        .order_by("occurred_at", Order::Desc)
        .order_by("created_at", Order::Desc)
        .limit(1)
        .take()
}

/// The printer's job that an earlier session left open, with whether it was last paused.
pub(in crate::printers) async fn open_job(
    pool: &PgPool,
    printer: Uuid,
) -> sqlx::Result<Option<Open>> {
    let capture = Query::select()
        .expr(1)
        .from("timelapses")
        .and_where(Expr::col("id").equals(("j", "id")))
        .and_where(Expr::col("kind").eq("layers"))
        .and_where(Expr::col("state").eq("capturing"))
        .take();
    let paused = latest_event(Expr::col(("j", "id")), &["paused", "resumed"])
        .expr(Expr::col("kind").eq("paused"))
        .take();
    let (sql, args) = jobs_with_printer()
        .columns([("j", "id"), ("j", "printer_job_id"), ("j", "name")])
        .expr_as(
            CaseStatement::new().case(
                Expr::col(("j", "observed_binding")).ne(Expr::col(("p", "connection_revision"))),
                Expr::col(("j", "observed_binding")),
            ),
            "retired_binding",
        )
        .expr_as(Expr::exists(capture), "capture_layers")
        .expr_as(awaiting_flow(), "awaiting_flow")
        .expr_as(
            Func::coalesce([Expr::from(paused), Expr::val(false)]),
            "paused",
        )
        .and_where(Expr::col(("j", "printer_id")).eq(printer))
        .and_where(Expr::col(("j", "ended_at")).is_null())
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_optional(pool)
        .await
}

/// A late report from a known, ended job must not reopen it or replace a
/// newer running job. Never deduplicate by filename alone or across bindings.
pub(in crate::printers) async fn already_ended(
    pool: &PgPool,
    printer: Uuid,
    native: &str,
) -> sqlx::Result<bool> {
    let ended = jobs_with_printer()
        .expr(1)
        .and_where(Expr::col(("j", "printer_id")).eq(printer))
        .and_where(Expr::col(("j", "printer_job_id")).eq(native))
        .and_where(Expr::col(("j", "ended_at")).is_not_null())
        .and_where(Expr::col(("j", "observed_binding")).equals(("p", "connection_revision")))
        .take();
    let (sql, args) = Query::select()
        .expr(Expr::exists(ended))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_one(pool)
        .await
}

/// The printer's latest ended job, so a restarted session can still record what a job the printer
/// reports as ended used.
pub(in crate::printers) async fn last_ended(
    pool: &PgPool,
    printer: Uuid,
) -> sqlx::Result<Option<Open>> {
    let latest = Query::select()
        .column("id")
        .from("jobs")
        .and_where(Expr::col("printer_id").eq(printer))
        .and_where(Expr::col("ended_at").is_not_null())
        .order_by("ended_at", Order::Desc)
        .limit(1)
        .take();
    let ended = Query::select()
        .expr(1)
        .from("job_events")
        .and_where(Expr::col("job_id").equals(("j", "id")))
        .and_where(Expr::col("kind").is_in(["finished", "stopped", "failed"]))
        .take();
    let (sql, args) = jobs_with_printer()
        .columns([("j", "id"), ("j", "printer_job_id"), ("j", "name")])
        .expr_as(Expr::val(false), "paused")
        .expr_as(Expr::val(false), "capture_layers")
        .expr_as(Expr::val(None::<Uuid>), "retired_binding")
        .expr_as(awaiting_flow(), "awaiting_flow")
        .and_where(Expr::col(("j", "id")).eq(Expr::from(latest)))
        .and_where(Expr::col(("j", "observed_binding")).equals(("p", "connection_revision")))
        .and_where(Expr::exists(ended))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_optional(pool)
        .await
}

/// The errors a job has recorded.
pub(in crate::printers) async fn noted(pool: &PgPool, job: Uuid) -> sqlx::Result<Vec<Noted>> {
    let (sql, args) = Query::select()
        .columns(["message", "code", "said"])
        .from("job_events")
        .and_where(Expr::col("job_id").eq(job))
        .and_where(Expr::col("kind").eq("error"))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_all(pool)
        .await
}
