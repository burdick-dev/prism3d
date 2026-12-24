use sea_query::{Asterisk, Expr, ExprTrait, Func, JoinType, Order, Query, SelectStatement};

use super::Row;
use crate::database::{
    Pool,
    expressions::{current_spot_text, home_spot_text, json_text, stored_spool},
    query_pool,
};

/// Find the latest move before deciding whether it left the spool without a place.
fn latest_move() -> SelectStatement {
    Query::select()
        .column(("e", "id"))
        .from_as("spool_events", "e")
        .and_where(Expr::col(("e", "spool_id")).equals(("s", "id")))
        .and_where(Expr::col(("e", "kind")).eq("moved"))
        .order_by(("e", "position"), Order::Desc)
        .limit(1)
        .take()
}

/// The spools you have, archived spools and spools on order left out, in the order they were
/// added.
pub async fn rows(pool: &Pool) -> sqlx::Result<Vec<Row>> {
    let engine = pool.engine();
    let has_rfid = Query::select()
        .expr(Expr::Constant(1.into()))
        .from_as("spool_tags", "t")
        .and_where(Expr::col(("t", "spool_id")).equals(("s", "id")))
        .and_where(Expr::col(("t", "kind")).ne("nfc"))
        .and_where(Expr::col(("t", "released_at")).is_null())
        .take();
    query_pool!(
        pool,
        Query::select()
            .columns([("s", "id"), ("s", "code")])
            .expr_as(stored_spool(engine), "details")
            .expr_as(
                Expr::col(("s", "remaining_weight_grams")).cast_as("double precision"),
                "remaining_grams",
            )
            .expr_as(
                Expr::col(("s", "starting_weight_grams")).cast_as("double precision"),
                "starting_grams",
            )
            .expr_as(Expr::col(("p", "id")), "place_id")
            .expr_as(Expr::col(("p", "code")), "place_code")
            .expr_as(Expr::col(("p", "name")), "place_name")
            .expr_as(Expr::col(("p", "kind")), "place_kind")
            .expr_as(current_spot_text(engine), "place_path")
            .columns([("s", "spot_column"), ("s", "spot_row"), ("s", "position")])
            .expr_as(Expr::exists(has_rfid), "has_rfid")
            .expr_as(home_spot_text(engine), "home_path")
            .expr_as(
                json_text(engine, Expr::col(("m", "detail")), &["from"]),
                "left_from"
            )
            .expr_as(
                Expr::case(
                    Expr::col(("m", "id")).is_not_null(),
                    Expr::col(("s", "placed_at"))
                )
                .finally(Expr::null()),
                "left_at",
            )
            .columns([("s", "seller"), ("s", "order_number")])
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
            .join_as(
                JoinType::LeftJoin,
                "spool_events",
                "m",
                Expr::col(("s", "place_id"))
                    .is_null()
                    .and(Expr::col(("m", "id")).eq(latest_move()))
                    .and(json_text(engine, Expr::col(("m", "detail")), &["to"]).is_null()),
            )
            .and_where(Expr::col(("s", "archived_at")).is_null())
            .and_where(Expr::col(("s", "on_order")).not())
            .order_by(("s", "number"), Order::Asc),
        query_as_with,
        fetch_all
    )
}

pub(super) async fn counts(pool: &Pool) -> sqlx::Result<(i64, i64)> {
    let count = Func::count(Expr::col(Asterisk));
    query_pool!(
        pool,
        Query::select()
            .expr(
                count.clone().filter(
                    Expr::col("archived_at")
                        .is_not_null()
                        .and(Expr::col("removed_at").is_null()),
                ),
            )
            .expr(count.filter(Expr::col("on_order")))
            .from("spools"),
        query_as_with,
        fetch_one
    )
}
