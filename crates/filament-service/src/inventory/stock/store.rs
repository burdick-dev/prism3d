use sea_query::{
    BinOper, Expr, ExprTrait, Func, JoinType, LockType, Order, PostgresQueryBuilder, Query,
    SelectStatement,
};
use sea_query_sqlx::SqlxBinder;
use sqlx::{AssertSqlSafe, PgExecutor};

use super::{Change, LoadedSlot, Row, StockReadError, StockSpool, Uuid, unavailable};
use crate::details::stored;

pub(super) async fn repeatable_snapshot(tx: &mut Change<'_>) -> sqlx::Result<()> {
    // SeaQuery has no SET TRANSACTION statement. The place and stock reads must see one snapshot.
    // ast-grep-ignore: owner-handwritten-query
    sqlx::query("set transaction isolation level repeatable read, read only")
        .execute(&mut **tx)
        .await?;
    Ok(())
}

fn in_stock() -> Expr {
    Expr::col(("s", "archived_at"))
        .is_null()
        .and(Expr::col(("s", "removed_at")).is_null())
        .and(Expr::col(("s", "on_order")).not())
}

fn stock() -> SelectStatement {
    Query::select()
        .columns([
            ("s", "id"),
            ("s", "place_id"),
            ("s", "position"),
            ("s", "spot_column"),
            ("s", "spot_row"),
        ])
        .expr_as(Expr::cust(stored!()), "details")
        .expr_as(
            Func::cast_as(Expr::col(("s", "catalog_id")), "text"),
            "catalog_color",
        )
        .expr_as(Expr::col(("s", "remaining_weight_grams")), "weight")
        .from_as("spools", "s")
        .and_where(in_stock())
        .order_by(("s", "number"), Order::Asc)
        .take()
}

pub(super) async fn stock_rows(
    db: impl PgExecutor<'_>,
    slot: Option<(Uuid, Option<i32>)>,
) -> Result<Vec<StockSpool>, StockReadError> {
    let mut query = stock();
    if let Some((place, position)) = slot {
        query
            .and_where(Expr::col(("s", "place_id")).eq(place))
            .and_where(
                Expr::col(("s", "position"))
                    .binary(BinOper::Custom("IS NOT DISTINCT FROM"), position),
            );
    }
    let (sql, args) = query.build_sqlx(PostgresQueryBuilder);
    let rows: Vec<Row> = sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_all(db)
        .await
        .map_err(unavailable)?;
    rows.into_iter().map(Row::stock).collect()
}

pub(super) async fn tagged_stock(
    db: impl PgExecutor<'_>,
    report: &LoadedSlot,
) -> Result<Option<StockSpool>, StockReadError> {
    let Some(tag) = &report.tag else {
        return Ok(None);
    };
    let (sql, args) = stock()
        .join_as(
            JoinType::InnerJoin,
            "spool_tags",
            "t",
            Expr::col(("t", "spool_id")).eq(Expr::col(("s", "id"))),
        )
        .and_where(Expr::col(("t", "released_at")).is_null())
        .and_where(Expr::col(("t", "kind")).eq(tag.kind.as_str()))
        .and_where(Expr::col(("t", "value")).eq(tag.value.trim().to_ascii_uppercase()))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_optional(db)
        .await
        .map_err(unavailable)?
        .map(Row::stock)
        .transpose()
}

pub(super) async fn shared_place(tx: &mut Change<'_>, id: Uuid) -> sqlx::Result<(String, String)> {
    let (sql, args) = Query::select()
        .columns(["code", "kind"])
        .from("places")
        .and_where(Expr::col("id").eq(id))
        .lock(LockType::Share)
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_one(&mut **tx)
        .await
}

pub(super) async fn eligible_spool(
    tx: &mut Change<'_>,
    spool: Uuid,
) -> sqlx::Result<Option<(String, Option<Uuid>)>> {
    let (sql, args) = Query::select()
        .columns(["code", "place_id"])
        .from_as("spools", "s")
        .and_where(Expr::col(("s", "id")).eq(spool))
        .and_where(in_stock())
        .lock(LockType::Update)
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_optional(&mut **tx)
        .await
}

pub(super) async fn has_rfid(tx: &mut Change<'_>, spool: Uuid) -> sqlx::Result<bool> {
    let tag = Query::select()
        .expr(Expr::Constant(1.into()))
        .from("spool_tags")
        .and_where(Expr::col("released_at").is_null())
        .and_where(Expr::col("spool_id").eq(spool))
        .and_where(Expr::col("kind").ne("nfc"))
        .take();
    let (sql, args) = Query::select()
        .expr(Expr::exists(tag))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_one(&mut **tx)
        .await
}
