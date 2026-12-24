use crate::database::{
    Engine, Read,
    expressions::{stored_spool, uuid_text},
    query_read, query_tx,
};
use sea_query::{BinOper, Expr, ExprTrait, JoinType, LockType, Order, Query, SelectStatement};

use super::{Change, LoadedSlot, Row, StockReadError, StockSpool, Uuid, unavailable};

fn in_stock() -> Expr {
    Expr::col(("s", "archived_at"))
        .is_null()
        .and(Expr::col(("s", "removed_at")).is_null())
        .and(Expr::col(("s", "on_order")).not())
}

fn stock(engine: Engine) -> SelectStatement {
    Query::select()
        .columns([
            ("s", "id"),
            ("s", "place_id"),
            ("s", "position"),
            ("s", "spot_column"),
            ("s", "spot_row"),
        ])
        .expr_as(stored_spool(engine), "details")
        .expr_as(
            uuid_text(engine, Expr::col(("s", "catalog_id"))),
            "catalog_color",
        )
        .expr_as(Expr::col(("s", "remaining_weight_grams")), "weight")
        .from_as("spools", "s")
        .and_where(in_stock())
        .order_by(("s", "number"), Order::Asc)
        .take()
}

pub(super) async fn stock_rows(
    db: Read<'_, '_>,
    slot: Option<(Uuid, Option<i32>)>,
) -> Result<Vec<StockSpool>, StockReadError> {
    let mut query = stock(db.engine());
    if let Some((place, position)) = slot {
        query
            .and_where(Expr::col(("s", "place_id")).eq(place))
            .and_where(
                Expr::col(("s", "position"))
                    .binary(BinOper::Custom("IS NOT DISTINCT FROM"), position),
            );
    }
    let rows: Vec<Row> = query_read!(db, query, query_as_with, fetch_all).map_err(unavailable)?;
    rows.into_iter().map(Row::stock).collect()
}

pub(super) async fn tagged_stock(
    db: Read<'_, '_>,
    report: &LoadedSlot,
) -> Result<Option<StockSpool>, StockReadError> {
    let Some(tag) = &report.tag else {
        return Ok(None);
    };
    let mut statement = stock(db.engine());
    query_read!(
        db,
        statement
            .join_as(
                JoinType::InnerJoin,
                "spool_tags",
                "t",
                Expr::col(("t", "spool_id")).eq(Expr::col(("s", "id"))),
            )
            .and_where(Expr::col(("t", "released_at")).is_null())
            .and_where(Expr::col(("t", "kind")).eq(tag.kind.as_str()))
            .and_where(Expr::col(("t", "value")).eq(tag.value.trim().to_ascii_uppercase())),
        query_as_with,
        fetch_optional
    )
    .map_err(unavailable)?
    .map(Row::stock)
    .transpose()
}

pub(super) async fn shared_place(tx: &mut Change<'_>, id: Uuid) -> sqlx::Result<(String, String)> {
    query_tx!(
        &mut *tx,
        Query::select()
            .columns(["code", "kind"])
            .from("places")
            .and_where(Expr::col("id").eq(id))
            .lock(LockType::Share),
        query_as_with,
        fetch_one
    )
}

pub(super) async fn eligible_spool(
    tx: &mut Change<'_>,
    spool: Uuid,
) -> sqlx::Result<Option<(String, Option<Uuid>)>> {
    query_tx!(
        &mut *tx,
        Query::select()
            .columns(["code", "place_id"])
            .from_as("spools", "s")
            .and_where(Expr::col(("s", "id")).eq(spool))
            .and_where(in_stock())
            .lock(LockType::Update),
        query_as_with,
        fetch_optional
    )
}

pub(super) async fn has_rfid(tx: &mut Change<'_>, spool: Uuid) -> sqlx::Result<bool> {
    let tag = Query::select()
        .expr(Expr::Constant(1.into()))
        .from("spool_tags")
        .and_where(Expr::col("released_at").is_null())
        .and_where(Expr::col("spool_id").eq(spool))
        .and_where(Expr::col("kind").ne("nfc"))
        .take();
    query_tx!(
        &mut *tx,
        Query::select().expr(Expr::exists(tag)),
        query_scalar_with,
        fetch_one
    )
}
