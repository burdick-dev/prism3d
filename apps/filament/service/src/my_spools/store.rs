use sea_query::extension::postgres::PgExpr;
use sea_query::{
    Asterisk, Expr, ExprTrait, Func, JoinType, Order, PostgresQueryBuilder, Query, SelectStatement,
};
use sea_query_sqlx::SqlxBinder;
use sqlx::{AssertSqlSafe, PgPool};

use super::Row;
use crate::details::stored;

/// The latest move, but only if it left the spool without a place.
fn left_place() -> SelectStatement {
    let latest_move = Query::select()
        .column(("e", "detail"))
        .from_as("spool_events", "e")
        .and_where(Expr::col(("e", "spool_id")).equals(("s", "id")))
        .and_where(Expr::col(("e", "kind")).eq("moved"))
        .order_by(("e", "position"), Order::Desc)
        .limit(1)
        .take();
    Query::select()
        .expr_as(
            Expr::col(("l", "detail")).cast_json_field("from"),
            "left_from",
        )
        .expr_as(Expr::col(("s", "placed_at")), "left_at")
        .from_subquery(latest_move, "l")
        .and_where(Expr::col(("l", "detail")).cast_json_field("to").is_null())
        .take()
}

/// The spools you have, archived spools and spools on order left out, in the order they were
/// added.
pub async fn rows(pool: &PgPool) -> sqlx::Result<Vec<Row>> {
    let has_rfid = Query::select()
        .expr(Expr::Constant(1.into()))
        .from_as("spool_tags", "t")
        .and_where(Expr::col(("t", "spool_id")).equals(("s", "id")))
        .and_where(Expr::col(("t", "kind")).ne("nfc"))
        .and_where(Expr::col(("t", "released_at")).is_null())
        .take();
    let (sql, args) = Query::select()
        .columns([("s", "id"), ("s", "code")])
        .expr_as(Expr::cust(stored!()), "details")
        .expr_as(
            Expr::col(("s", "remaining_weight_grams")).cast_as("float8"),
            "remaining_grams",
        )
        .expr_as(
            Expr::col(("s", "starting_weight_grams")).cast_as("float8"),
            "starting_grams",
        )
        .expr_as(Expr::col(("p", "id")), "place_id")
        .expr_as(Expr::col(("p", "code")), "place_code")
        .expr_as(Expr::col(("p", "name")), "place_name")
        .expr_as(Expr::col(("p", "kind")), "place_kind")
        .expr_as(
            Expr::cust("spot_text(p.name, p.column_count, p.row_count, s.spot_column, s.spot_row, s.position)"),
            "place_path",
        )
        .columns([("s", "spot_column"), ("s", "spot_row"), ("s", "position")])
        .expr_as(Expr::exists(has_rfid), "has_rfid")
        .expr_as(
            Expr::cust("spot_text(h.name, h.column_count, h.row_count, s.home_column, s.home_row, null)"),
            "home_path",
        )
        .columns([
            ("m", "left_from"),
            ("m", "left_at"),
            ("s", "seller"),
            ("s", "order_number"),
        ])
        .from_as("spools", "s")
        .join_as(
            JoinType::LeftJoin,
            "filament_places",
            "p",
            Expr::col(("p", "id")).equals(("s", "place_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            "places",
            "h",
            Expr::col(("h", "id")).equals(("s", "home_place_id")),
        )
        .join_lateral(
            JoinType::LeftJoin,
            left_place(),
            "m",
            Expr::col(("s", "place_id")).is_null(),
        )
        .and_where(Expr::col(("s", "archived_at")).is_null())
        .and_where(Expr::col(("s", "on_order")).not())
        .order_by(("s", "number"), Order::Asc)
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_all(pool)
        .await
}

pub(super) async fn counts(pool: &PgPool) -> sqlx::Result<(i64, i64)> {
    let count = Func::count(Expr::col(Asterisk));
    let (sql, args) = Query::select()
        .expr(
            count.clone().filter(
                Expr::col("archived_at")
                    .is_not_null()
                    .and(Expr::col("removed_at").is_null()),
            ),
        )
        .expr(count.filter(Expr::col("on_order")))
        .from("spools")
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_one(pool)
        .await
}
