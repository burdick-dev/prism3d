use rust_decimal::Decimal;
use sea_query::{Expr, ExprTrait, Func, Order, PostgresQueryBuilder, Query};
use sea_query_sqlx::SqlxBinder;
use serde::Serialize;
use sqlx::{AssertSqlSafe, PgPool};
use uuid::Uuid;

use crate::history::Change;

const HOLDERS: &str = "reusable_spool_types";
const EMPTY_WEIGHT: &str = "empty_weight_grams";

#[derive(Debug, Serialize)]
pub(super) struct ReusableSpool {
    id: Uuid,
    name: String,
    empty_grams: f64,
}

impl From<(Uuid, String, f64)> for ReusableSpool {
    fn from((id, name, empty_grams): (Uuid, String, f64)) -> Self {
        Self {
            id,
            name,
            empty_grams,
        }
    }
}

fn projection() -> [Expr; 3] {
    // The API returns the database's float conversion, not the exact weight used for stock.
    [
        Expr::col("id"),
        Expr::col("name"),
        Func::cast_as(Expr::col(EMPTY_WEIGHT), "float8").into(),
    ]
}

pub(super) async fn list(pool: &PgPool) -> sqlx::Result<Vec<ReusableSpool>> {
    let (sql, args) = Query::select()
        .exprs(projection())
        .from(HOLDERS)
        .order_by_expr(Func::lower(Expr::col("name")).into(), Order::Asc)
        .order_by("id", Order::Asc)
        .build_sqlx(PostgresQueryBuilder);
    let rows: Vec<(Uuid, String, f64)> = sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_all(pool)
        .await?;
    Ok(rows.into_iter().map(ReusableSpool::from).collect())
}

pub(super) async fn add(
    pool: &PgPool,
    id: Uuid,
    name: String,
    empty: Decimal,
) -> sqlx::Result<ReusableSpool> {
    let (sql, args) = Query::insert()
        .into_table(HOLDERS)
        .columns(["id", "name", EMPTY_WEIGHT])
        .values([Expr::val(id), Expr::val(name), Expr::val(empty)])
        .expect("each reusable spool column has one value")
        .returning(Query::returning().exprs(projection()))
        .build_sqlx(PostgresQueryBuilder);
    let row: (Uuid, String, f64) = sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_one(pool)
        .await?;
    Ok(ReusableSpool::from(row))
}

pub(super) async fn find(
    change: &mut Change<'_>,
    id: Uuid,
) -> sqlx::Result<Option<(String, Decimal)>> {
    let (sql, args) = Query::select()
        .columns(["name", EMPTY_WEIGHT])
        .from(HOLDERS)
        .and_where(Expr::col("id").eq(id))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_optional(&mut **change)
        .await
}

pub(super) async fn set_holder(
    change: &mut Change<'_>,
    spool: Uuid,
    holder: Uuid,
) -> sqlx::Result<()> {
    let (sql, args) = Query::update()
        .table("spools")
        .value("own_spool_weight_grams", Expr::null())
        .value("reusable_spool_type_id", holder)
        .and_where(Expr::col("id").eq(spool))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(&mut **change)
        .await?;
    Ok(())
}
