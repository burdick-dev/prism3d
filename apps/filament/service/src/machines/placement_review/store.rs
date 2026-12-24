use crate::database::{Pool, expressions::in_array, query_pool, query_tx};
use sea_query::{BinOper, Expr, ExprTrait, Order, Query, SelectStatement};
use uuid::Uuid;

use super::BySlot;
use crate::history::Change;

fn active_occupants() -> SelectStatement {
    Query::select()
        .from("spools")
        .and_where(Expr::col("archived_at").is_null())
        .and_where(Expr::col("removed_at").is_null())
        .and_where(Expr::col("on_order").not())
        .take()
}

pub(super) async fn lock_occupants(
    tx: &mut Change<'_>,
    place: Uuid,
    position: Option<i32>,
) -> sqlx::Result<Vec<Uuid>> {
    query_tx!(
        &mut *tx,
        active_occupants()
            .column("id")
            .and_where(Expr::col("place_id").eq(place))
            .and_where(
                Expr::col("position").binary(BinOper::Custom("IS NOT DISTINCT FROM"), position)
            )
            .order_by("number", Order::Asc)
            .lock_exclusive(),
        query_scalar_with,
        fetch_all
    )
}

pub(super) async fn preview_occupants(db: &Pool, places: Vec<Uuid>) -> sqlx::Result<BySlot> {
    let rows: Vec<(Uuid, Option<i32>, Uuid)> = query_pool!(
        db,
        active_occupants()
            .columns(["place_id", "position", "id"])
            .and_where(in_array(db.engine(), Expr::col("place_id"), places))
            .order_by("number", Order::Asc),
        query_as_with,
        fetch_all
    )?;
    let mut by_slot = BySlot::new();
    for (place, position, spool) in rows {
        by_slot.entry((place, position)).or_default().push(spool);
    }
    Ok(by_slot)
}
