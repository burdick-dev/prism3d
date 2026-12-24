use sea_query::{
    CaseStatement, Expr, ExprTrait, Func, JoinType, Order, PostgresQueryBuilder, Query,
    SelectStatement,
};
use sea_query_sqlx::SqlxBinder;
use sqlx::{AssertSqlSafe, PgConnection};
use uuid::Uuid;

use super::Session;

pub(super) async fn list(db: &mut PgConnection, place: Uuid) -> sqlx::Result<Vec<Session>> {
    let peak = Query::select()
        .expr(Func::max(Expr::col("celsius")))
        .from("assisted_temperatures")
        .and_where(Expr::col("session_id").equals(("d", "id")))
        .take();
    let active = Expr::col(("d", "active"));
    let status = CaseStatement::new()
        .case(active.clone(), "active")
        .case(Expr::col(("d", "reason")).is_null(), "recorded")
        .finally("review");
    let temperature = CaseStatement::new()
        .case(active.clone(), peak)
        .finally(Expr::col(("d", "peak_temperature_celsius")));
    let spools = CaseStatement::new()
        .case(active, active_visits())
        .finally(Func::coalesce([
            Expr::from(recorded_visits()),
            Expr::col(("d", "suggestions")),
        ]));
    let (sql, args) = Query::select()
        .columns(
            [
                "id",
                "revision",
                "reason",
                "started_at",
                "ended_at",
                "detected_start",
                "detected_end",
                "last_reading",
                "corrected",
                "peak_watts",
                "energy_kwh",
                "target_temperature_celsius",
                "target_seconds",
                "power_interrupted",
            ]
            .map(|column| ("d", column)),
        )
        .expr_as(Expr::cust("NULL::float8"), "watts")
        .expr_as(status, "status")
        .expr_as(temperature, "peak_temperature_celsius")
        .expr_as(spools, "spools")
        .from_as("dryer_sessions", "d")
        .and_where(Expr::col(("d", "place_id")).eq(place))
        .order_by(("d", "active"), Order::Desc)
        .order_by(("d", "started_at"), Order::Desc)
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_all(db)
        .await
}

fn active_visits() -> SelectStatement {
    Query::select()
        .expr(ordered_visits(("v", "arrived_at"), ("v", "left_at")))
        .from_as("assisted_visits", "v")
        .join_as(
            JoinType::InnerJoin,
            "spools",
            "s",
            Expr::col(("s", "id")).equals(("v", "spool_id")),
        )
        .and_where(Expr::col(("v", "session_id")).equals(("d", "id")))
        .take()
}

/// Resolve completed participation from inventory, not a second saved list:
/// deleting a duplicate spool can transfer its drying entries to a replacement.
fn recorded_visits() -> SelectStatement {
    Query::select()
        .expr(ordered_visits(("e", "started_at"), ("e", "automatic_end")))
        .from_as("drying_entries", "e")
        .join_as(
            JoinType::InnerJoin,
            "drying_entry_spools",
            "l",
            Expr::col(("l", "drying_entry_id")).equals(("e", "id")),
        )
        .join_as(
            JoinType::InnerJoin,
            "spools",
            "s",
            Expr::col(("s", "id")).equals(("l", "spool_id")),
        )
        .and_where(Expr::col(("e", "automatic_session_id")).equals(("d", "id")))
        .take()
}

fn ordered_visits(start: (&'static str, &'static str), end: (&'static str, &'static str)) -> Expr {
    Expr::cust_with_exprs(
        "jsonb_agg(jsonb_build_object('code', $1, 'started_at', $2, 'ended_at', $3) ORDER BY $2, $1)",
        [Expr::col(("s", "code")), Expr::col(start), Expr::col(end)],
    )
}
