//! Opt-in recording of observed jobs. A printer session never waits for a
//! camera, FTPS transfer or video encoder to finish.
mod capture;
mod edits;
mod encode;
mod library;
mod native;
mod worker;

use axum::Router;
use sea_query::{Expr, ExprTrait, Func, JoinType, PostgresQueryBuilder, Query};
use sea_query_sqlx::SqlxBinder;
use serde::Serialize;
use sqlx::{AssertSqlSafe, PgConnection};
use uuid::Uuid;

use crate::app::AppState;
use crate::postgres::epoch_numeric as epoch;

pub(super) use capture::Recorder;
pub use worker::run_timelapses;

const MAX_VIDEO: usize = 128 * 1024 * 1024;

pub(super) fn routes() -> Router<AppState> {
    library::routes()
        .merge(edits::routes())
        .merge(native::routes())
}

/// Snapshot the workshop decision when the printer accepts the job. Neither
/// a reconnect nor a preference edit can enable recording halfway through.
pub(super) async fn open(db: &mut PgConnection, job: Uuid) -> sqlx::Result<bool> {
    let basename = Func::cust("regexp_replace").args([
        Expr::col(("j", "name")),
        Expr::val(r"^.*[/\\]"),
        Expr::val(""),
    ]);
    let name = Func::coalesce([
        Func::cust("nullif")
            .args([Expr::from(basename), Expr::val("")])
            .into(),
        Expr::val("Untitled print"),
    ]);
    let opening = Query::select()
        .columns([("j", "id"), ("j", "id"), ("p", "id"), ("p", "name")])
        .expr(name)
        .column(("p", "timelapse_mode"))
        .expr("capturing")
        .column(("p", "still_revision"))
        .expr(Func::coalesce([
            Expr::col(("p", "camera_rotation")),
            Expr::val(0_i16),
        ]))
        .from_as("jobs", "j")
        .join_as(
            JoinType::InnerJoin,
            "printers",
            "p",
            Expr::col(("j", "printer_id"))
                .equals(("p", "id"))
                .and(Expr::col(("j", "observed_binding")).equals(("p", "connection_revision"))),
        )
        .and_where(Expr::col(("j", "id")).eq(job))
        .and_where(
            Expr::col(("p", "timelapse_mode"))
                .eq("layers")
                .or(Expr::col(("p", "timelapse_mode"))
                    .eq("bambu")
                    .and(Expr::col(("p", "protocol")).eq("bambu"))),
        )
        .take();
    let (sql, args) = Query::insert()
        .into_table("timelapses")
        .columns([
            "id",
            "job_id",
            "printer_id",
            "printer_name",
            "name",
            "kind",
            "state",
            "still_revision",
            "rotation",
        ])
        .select_from(opening)
        .expect("the opening query selects each timelapse column")
        .returning(Query::returning().expr(Expr::col("kind").eq("layers")))
        .build_sqlx(PostgresQueryBuilder);
    let layers = sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_optional(db)
        .await?;
    Ok(layers.unwrap_or(false))
}

fn json(value: impl Serialize) -> sqlx::Result<Expr> {
    crate::postgres::json(value).map(Expr::val)
}

fn empty_choices() -> Expr {
    Expr::val(serde_json::Value::Array(Vec::new()))
}
