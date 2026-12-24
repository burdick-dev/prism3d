use sea_query::{
    Asterisk, CaseStatement, Expr, ExprTrait, Func, JoinType, Order, PostgresQueryBuilder, Query,
    SelectStatement, UnionType,
};
use sea_query_sqlx::SqlxBinder;
use serde_json::Value;
use sqlx::{AssertSqlSafe, PgTransaction, types::Json};
use uuid::Uuid;

use super::SpoolPrint;
use crate::Mode;

/// How many prints the spool page lists.
const SHOWN: u64 = 4;

/// PostgreSQL decodes the JSON batch using the display row's native types in one upsert.
pub(super) async fn save_summaries(
    tx: &mut PgTransaction<'_>,
    jobs: Vec<Value>,
) -> sqlx::Result<()> {
    // ast-grep-ignore: owner-handwritten-query
    sqlx::query(
        "insert into filament_job_display
         select * from jsonb_populate_recordset(null::filament_job_display, $1)
         on conflict (id) do update set name = excluded.name, printer = excluded.printer,
             started_at = excluded.started_at, ended_at = excluded.ended_at,
             state = excluded.state, progress = excluded.progress",
    )
    .bind(Json(jobs))
    .execute(&mut **tx)
    .await?;
    Ok(())
}

pub(super) async fn recent(
    tx: &mut PgTransaction<'_>,
    spools: &[Uuid],
    mode: Mode,
) -> sqlx::Result<Vec<SpoolPrint>> {
    let requested = Query::select()
        .distinct()
        .expr_as(Func::cust("unnest").arg(spools.to_vec()), "id")
        .take();
    // Keep both limits per spool, and don't reference bundled tables in standalone modes.
    let prints = match mode {
        Mode::Standalone | Mode::HomeAssistant => client_prints(),
        Mode::Bundled => Query::select()
            .column(Asterisk)
            .from_subquery(machine_prints(), "machine_prints")
            .union(UnionType::All, client_prints())
            .take(),
    };
    let newest = Query::select()
        .column(Asterisk)
        .from_subquery(prints, "prints")
        .order_by("at", Order::Desc)
        .order_by("job_id", Order::Asc)
        .limit(SHOWN)
        .take();
    let (sql, args) = Query::select()
        .expr_as(Expr::col(("requested", "id")), "spool_id")
        .column(("p", Asterisk))
        .from_subquery(requested, "requested")
        .join_lateral(JoinType::InnerJoin, newest, "p", Expr::val(true))
        .order_by(("requested", "id"), Order::Asc)
        .order_by(("p", "at"), Order::Desc)
        .order_by(("p", "job_id"), Order::Asc)
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_all(&mut **tx)
        .await
}

fn client_prints() -> SelectStatement {
    let outcome = Expr::col("outcome");
    let state = CaseStatement::new()
        .case(outcome.clone().eq("cancelled"), "stopped")
        .finally(Func::coalesce([outcome, Expr::val("ended")]));
    Query::select()
        .expr_as(Expr::col("id"), "job_id")
        .columns(["name", "printer"])
        .expr_as(Expr::col("updated_at"), "at")
        .expr_as(state, "state")
        .expr_as(Func::cast_as(Expr::null(), "float8"), "progress")
        .expr_as(Func::cast_as(Expr::col("grams"), "float8"), "grams")
        .from("client_prints")
        .and_where(Expr::col("spool_id").equals(("requested", "id")))
        .order_by("updated_at", Order::Desc)
        .order_by("id", Order::Asc)
        .limit(SHOWN)
        .take()
}

fn machine_prints() -> SelectStatement {
    let at = Func::coalesce([
        Expr::col(("j", "ended_at")),
        Expr::col(("j", "started_at")),
        Func::min(Expr::col(("sp", "usage_at"))).into(),
        Func::min(Expr::col(("sp", "created_at"))).into(),
    ]);
    let missing_state = CaseStatement::new()
        .case(
            Expr::from(Func::cust("bool_and").arg(Expr::col(("sp", "settled")))),
            "ended",
        )
        .finally("printing");
    let state = Func::coalesce([Expr::col(("j", "state")), missing_state.into()]);
    Query::select()
        .column(("sp", "job_id"))
        .columns([("j", "name"), ("j", "printer")])
        .expr_as(at, "at")
        .expr_as(state, "state")
        .column(("j", "progress"))
        .expr_as(
            Func::cast_as(Func::sum(Expr::col(("sp", "grams"))), "float8"),
            "grams",
        )
        .from_as("spool_prints", "sp")
        .join_as(
            JoinType::LeftJoin,
            "filament_job_display",
            "j",
            Expr::col(("j", "id")).equals(("sp", "job_id")),
        )
        .and_where(Expr::col(("sp", "spool_id")).equals(("requested", "id")))
        .group_by_columns([("sp", "job_id"), ("j", "id")])
        .order_by("at", Order::Desc)
        .order_by(("sp", "job_id"), Order::Asc)
        .limit(SHOWN)
        .take()
}
