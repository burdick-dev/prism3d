use crate::database::{Pool, query_pool};
use sea_query::{BinOper, Expr, ExprTrait, JoinType, NullOrdering, Order, Query, SelectStatement};
use uuid::Uuid;

use super::{Report, SlotPlace, Tagged};
use crate::machines::SelectedSlot;

pub(super) async fn slot_place(
    pool: &Pool,
    id: Uuid,
) -> sqlx::Result<Option<(Uuid, String, String)>> {
    query_pool!(
        pool,
        Query::select()
            .columns(["id", "code", "name"])
            .from("places")
            .and_where(Expr::col("id").eq(id)),
        query_as_with,
        fetch_optional
    )
}

pub(super) async fn report(pool: &Pool, slot: &SelectedSlot) -> sqlx::Result<Report> {
    query_pool!(
        pool,
        Query::select()
            .columns(["tag_kind", "tag", "brand", "product", "color"])
            .from("filament_slot_display")
            .and_where(Expr::col("place_id").eq(slot.place_id))
            .and_where(Expr::col("position").eq(slot.inventory_position().unwrap_or(1)))
            .and_where(Expr::col("loaded")),
        query_as_with,
        fetch_optional
    )
    .map(Option::unwrap_or_default)
}

fn projected_spool(engine: crate::Engine) -> SelectStatement {
    Query::select()
        .columns([("s", "code"), ("s", "remaining_weight_grams")])
        .expr_as(
            crate::database::expressions::stored_spool(engine),
            "details",
        )
        .from_as("spools", "s")
        .and_where(Expr::col(("s", "archived_at")).is_null())
        .take()
}

/// The spool most recently placed here, when the tag does not identify one.
pub(super) async fn placed(pool: &Pool, place: &SlotPlace) -> sqlx::Result<Option<Tagged>> {
    query_pool!(
        pool,
        projected_spool(pool.engine())
            .and_where(Expr::col(("s", "place_id")).eq(place.id))
            .and_where(
                Expr::col(("s", "position"))
                    .binary(BinOper::Custom("IS NOT DISTINCT FROM"), place.position),
            )
            .order_by_with_nulls(("s", "placed_at"), Order::Desc, NullOrdering::Last)
            .order_by(("s", "number"), Order::Asc)
            .limit(1),
        query_as_with,
        fetch_optional
    )
}

pub(super) async fn tagged(pool: &Pool, kind: &str, tag: String) -> sqlx::Result<Option<Tagged>> {
    query_pool!(
        pool,
        projected_spool(pool.engine())
            .join_as(
                JoinType::InnerJoin,
                "spool_tags",
                "t",
                Expr::col(("t", "spool_id")).equals(("s", "id")),
            )
            .and_where(Expr::col(("t", "kind")).eq(kind))
            .and_where(Expr::col(("t", "value")).eq(tag))
            .and_where(Expr::col(("t", "released_at")).is_null())
            .and_where(Expr::col(("s", "removed_at")).is_null())
            .and_where(Expr::col(("s", "on_order")).not()),
        query_as_with,
        fetch_optional
    )
}
