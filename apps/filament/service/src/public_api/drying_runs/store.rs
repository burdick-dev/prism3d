use crate::database::{Engine, Read, Transaction, query_read, query_tx};
use sea_query::{
    Asterisk, CaseStatement, Expr, ExprTrait, Func, JoinType, LockType, Order, Query,
    SelectStatement, WindowStatement,
};
use uuid::Uuid;

use super::super::page::Page;
use super::{Filter, Row};

fn participants() -> SelectStatement {
    Query::select()
        .from_as("drying_entry_spools", "des")
        .join_as(
            JoinType::InnerJoin,
            "spools",
            "s",
            Expr::col(("s", "id")).equals(("des", "spool_id")),
        )
        .and_where(Expr::col(("des", "drying_entry_id")).equals(("e", "id")))
        .take()
}

fn run_source() -> CaseStatement {
    CaseStatement::new()
        .case(Expr::col(("e", "ams_spot_id")).is_not_null(), "ams")
        .case(Expr::col(("d", "target_seconds")).is_not_null(), "assisted")
        .case(
            Expr::col(("e", "automatic_session_id")).is_not_null(),
            "automatic",
        )
        .finally("person")
}

/// The runs the filter lets through, newest first, and the total before pagination.
pub(super) async fn rows(
    executor: Read<'_, '_>,
    filter: &Filter,
    page: Page,
) -> sqlx::Result<Vec<Row>> {
    let spools = participants()
        .column(("s", "code"))
        .order_by(("s", "number"), Order::Asc)
        .take();
    let spools = match executor.engine() {
        Engine::Postgres => Expr::cust_with_expr("array_to_json(ARRAY $1)", Expr::from(spools)),
        Engine::Sqlite => Expr::cust_with_expr(
            "(SELECT json_group_array(code) FROM ?) ",
            Expr::from(spools),
        ),
    };
    let spool_filter = filter.spool.as_deref().map(|code| {
        Expr::exists(
            participants()
                .expr(Expr::cust("1"))
                .and_where(Expr::col(("s", "code")).eq(code))
                .take(),
        )
    });
    // The cursor can contain a user-supplied offset beyond PostgreSQL's signed range.
    let offset = i64::try_from(page.offset)
        .unwrap_or(i64::MAX)
        .unsigned_abs();
    query_read!(
        executor,
        Query::select()
            .columns([
                ("e", "id"),
                ("e", "started_at"),
                ("e", "duration_seconds"),
                ("e", "temperature_celsius"),
                ("d", "target_seconds"),
                ("d", "target_temperature_celsius"),
                ("d", "peak_temperature_celsius"),
                ("e", "notes"),
                ("e", "updated_at"),
            ])
            .expr_as(run_source(), "source")
            .expr_as(Expr::col(("p", "code")), "place_code")
            .expr_as(Expr::col(("p", "name")), "place_name")
            .expr_as(spools, "spools")
            .expr_window_as(
                Func::count(Expr::col(Asterisk)),
                WindowStatement::new(),
                "total",
            )
            .from_as("drying_entries", "e")
            .join_as(
                JoinType::LeftJoin,
                "filament_places",
                "p",
                Expr::col(("p", "id")).equals(("e", "place_id")),
            )
            .join_as(
                JoinType::LeftJoin,
                "dryer_sessions",
                "d",
                Expr::col(("d", "id")).equals(("e", "automatic_session_id")),
            )
            .and_where_option(filter.id.map(|id| Expr::col(("e", "id")).eq(id)))
            .and_where_option(spool_filter)
            .and_where_option(
                filter
                    .place
                    .as_deref()
                    .map(|place| Expr::col(("p", "code")).eq(place)),
            )
            .and_where_option(
                filter
                    .since
                    .map(|since| Expr::col(("e", "started_at")).gte(since)),
            )
            .order_by(("e", "started_at"), Order::Desc)
            .order_by(("e", "id"), Order::Asc)
            .offset(offset)
            .limit(u64::try_from(page.limit).unwrap_or(i64::MAX.unsigned_abs())),
        query_as_with,
        fetch_all
    )
}

pub(super) async fn lock(change: &mut Transaction<'_>, id: Uuid) -> sqlx::Result<()> {
    query_tx!(
        change,
        Query::select()
            .expr(Expr::cust("1"))
            .from("drying_entries")
            .and_where(Expr::col("id").eq(id))
            .lock(LockType::Update),
        query_with,
        execute
    )?;
    Ok(())
}
