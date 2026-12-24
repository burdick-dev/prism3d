use crate::database::{
    Pool,
    expressions::{place_name, trim_spaces},
    query_pool, query_tx,
};
use sea_query::{
    BinOper, CaseStatement, Expr, ExprTrait, Func, JoinType, NullOrdering, Order, Query,
    SelectStatement,
};
use uuid::Uuid;

use super::Row;
use crate::history::Change;

pub(super) async fn already_linked(change: &mut Change<'_>, spool: Uuid) -> sqlx::Result<bool> {
    let active_tag = Query::select()
        .expr(Expr::val(1_i32))
        .from("spool_tags")
        .and_where(Expr::col("spool_id").eq(spool))
        .and_where(Expr::col("kind").ne("nfc"))
        .and_where(Expr::col("released_at").is_null())
        .take();
    query_tx!(
        &mut *change,
        Query::select().expr(Expr::exists(active_tag)),
        query_scalar_with,
        fetch_one
    )
}

fn already_claimed(tag: Expr) -> SelectStatement {
    Query::select()
        .expr(Expr::val(1_i32))
        .from_as("spool_tags", "t")
        .and_where(Expr::col(("t", "kind")).equals(("pp", "tag_kind")))
        .and_where(Expr::col(("t", "value")).eq(tag))
        .and_where(Expr::col(("t", "released_at")).is_null())
        .take()
}

fn most_recent_occupant() -> SelectStatement {
    let ams_slot = CaseStatement::new().case(
        Expr::col(("p", "kind")).eq("ams"),
        Expr::col(("pp", "position")),
    );
    Query::select()
        .column(("s", "code"))
        .from_as("spools", "s")
        .and_where(Expr::col(("s", "place_id")).equals(("p", "id")))
        .and_where(Expr::col(("s", "archived_at")).is_null())
        .and_where(
            Expr::col(("s", "position")).binary(BinOper::Custom("IS NOT DISTINCT FROM"), ams_slot),
        )
        .order_by_with_nulls(("s", "placed_at"), Order::Desc, NullOrdering::First)
        .order_by(("s", "number"), Order::Asc)
        .limit(1)
        .take()
}

pub(super) async fn unlinked(pool: &Pool) -> sqlx::Result<Vec<Row>> {
    let engine = pool.engine();
    let trimmed = trim_spaces(engine, Expr::col(("pp", "tag")));
    let tag = Func::upper(trimmed.clone());
    let place = place_name(
        engine,
        [("p", "name"), ("p", "label"), ("pr", "name")].map(Expr::col),
    );
    query_pool!(
        pool,
        Query::select()
            .columns(
                [
                    "unit_id", "position", "holder", "material", "color", "brand", "product",
                ]
                .map(|column| ("pp", column)),
            )
            .expr_as(Expr::col(("p", "id")), "place_id")
            .expr_as(Expr::col(("pp", "printer_id")), "printer")
            .expr_as(Expr::col(("pp", "tag_kind")), "kind")
            .expr_as(tag.clone(), "value")
            .expr_as(place.clone(), "place")
            .expr_as(Expr::from(most_recent_occupant()), "placed")
            .from_as("filament_slot_display", "pp")
            .join_as(
                JoinType::InnerJoin,
                "filament_machine_display",
                "pr",
                Expr::col(("pr", "id")).equals(("pp", "printer_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                "places",
                "p",
                Expr::col(("p", "id")).equals(("pp", "place_id")),
            )
            .and_where(Expr::col(("pp", "loaded")))
            .and_where(trimmed.ne(""))
            .and_where(Expr::exists(already_claimed(tag.into())).not())
            .order_by(("p", "position"), Order::Asc)
            .order_by_expr(Func::lower(place).into(), Order::Asc)
            .order_by(("pp", "position"), Order::Asc),
        query_as_with,
        fetch_all
    )
}
