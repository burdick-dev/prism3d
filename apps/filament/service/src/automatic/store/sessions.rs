use crate::database::{Engine, Transaction, query_tx};
use sea_query::{CaseStatement, Expr, ExprTrait, Func, JoinType, Order, Query, SelectStatement};
use uuid::Uuid;

use super::Session;

pub(super) async fn list(db: &mut Transaction<'_>, place: Uuid) -> sqlx::Result<Vec<Session>> {
    let engine = db.engine();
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
        .case(active, active_visits(engine))
        .finally(Func::coalesce([
            Expr::from(recorded_visits(engine)),
            Expr::col(("d", "suggestions")),
        ]));
    query_tx!(
        db,
        Query::select()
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
            .expr_as(Expr::cust("CAST(NULL AS DOUBLE PRECISION)"), "watts")
            .expr_as(status, "status")
            .expr_as(temperature, "peak_temperature_celsius")
            .expr_as(spools, "spools")
            .from_as("dryer_sessions", "d")
            .and_where(Expr::col(("d", "place_id")).eq(place))
            .order_by(("d", "active"), Order::Desc)
            .order_by(("d", "started_at"), Order::Desc),
        query_as_with,
        fetch_all
    )
}

fn active_visits(engine: Engine) -> SelectStatement {
    Query::select()
        .expr(ordered_visits(
            engine,
            ("v", "arrived_at"),
            ("v", "left_at"),
        ))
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
fn recorded_visits(engine: Engine) -> SelectStatement {
    Query::select()
        .expr(ordered_visits(
            engine,
            ("e", "started_at"),
            ("e", "automatic_end"),
        ))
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

fn ordered_visits(
    engine: Engine,
    start: (&'static str, &'static str),
    end: (&'static str, &'static str),
) -> Expr {
    let (code, start, end) = (Expr::col(("s", "code")), Expr::col(start), Expr::col(end));
    match engine {
        Engine::Postgres => Expr::cust_with_exprs(
            "jsonb_agg(jsonb_build_object('code', $1, 'started_at', $2, 'ended_at', $3) ORDER BY $2, $1)",
            [code, start, end],
        ),
        // PostgreSQL's empty aggregate is NULL; keep the suggestions fallback.
        Engine::Sqlite => Expr::cust_with_exprs(
            "nullif(json_group_array(json_object('code', ?, 'started_at', ?, 'ended_at', ?) ORDER BY ?, ?), '[]')",
            [code.clone(), start.clone(), end, start, code],
        ),
    }
}
