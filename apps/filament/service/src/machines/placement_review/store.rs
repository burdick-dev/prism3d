use sea_query::{
    BinOper, Expr, ExprTrait, Order, PostgresQueryBuilder, Query, SelectStatement,
    extension::postgres::PgFunc,
};
use sea_query_sqlx::SqlxBinder;
use sqlx::{AssertSqlSafe, PgPool};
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
    let (sql, args) = active_occupants()
        .column("id")
        .and_where(Expr::col("place_id").eq(place))
        .and_where(Expr::col("position").binary(BinOper::Custom("IS NOT DISTINCT FROM"), position))
        .order_by("number", Order::Asc)
        .lock_exclusive()
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_all(&mut **tx)
        .await
}

pub(super) async fn preview_occupants(db: &PgPool, places: Vec<Uuid>) -> sqlx::Result<BySlot> {
    let (sql, args) = active_occupants()
        .columns(["place_id", "position"])
        .expr(Expr::cust("array_agg(id order by number)"))
        .and_where(Expr::col("place_id").eq(PgFunc::any(places)))
        .group_by_columns(["place_id", "position"])
        .build_sqlx(PostgresQueryBuilder);
    let rows: Vec<(Uuid, Option<i32>, Vec<Uuid>)> = sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_all(db)
        .await?;
    Ok(rows
        .into_iter()
        .map(|(place, position, spools)| ((place, position), spools))
        .collect())
}
