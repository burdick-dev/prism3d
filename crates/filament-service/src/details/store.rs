//! Catalog copy refresh. PostgreSQL keeps the advisory lock and bulk JSON update in this store.

use sea_query::{
    BinOper, Expr, ExprTrait, Func, LockType, Order, PostgresQueryBuilder, Query,
    extension::postgres::PgExpr,
};
use sea_query_sqlx::SqlxBinder;
use sqlx::{AssertSqlSafe, types::Json};

use super::{CopyUpdate, Linked};
use crate::history::Change;

// The same key for every instance so simultaneous startups refresh in turn.
const REFRESH_LOCK: i64 = 0x5350_4f4f_4c43_4f50;

pub(super) async fn lock_refresh(change: &mut Change<'_>) -> sqlx::Result<()> {
    let (sql, args) = Query::select()
        .expr(Func::cust("pg_advisory_xact_lock").arg(REFRESH_LOCK))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(&mut **change)
        .await?;
    Ok(())
}

pub(super) async fn outdated_copies(
    change: &mut Change<'_>,
    version: Option<&str>,
) -> sqlx::Result<Vec<Linked>> {
    let saved_version = Expr::col("details").cast_json_field("catalog_version");
    let (sql, args) = Query::select()
        .columns(["id", "details", "bought_as"])
        .expr_as(Func::cast_as(Expr::col("catalog_id"), "text"), "catalog_id")
        .expr_as(
            Func::cast_as(Expr::col("starting_weight_grams"), "float8"),
            "starting",
        )
        .from("spools")
        .and_where(Expr::col("catalog_id").is_not_null())
        .and_where(
            Expr::col("details")
                .is_null()
                .or(saved_version.binary(BinOper::Custom("IS DISTINCT FROM"), version)),
        )
        .order_by("number", Order::Asc)
        .lock(LockType::Update)
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_all(&mut **change)
        .await
}

/// Keep the PostgreSQL recordset expansion and data-modifying CTE together: history is written
/// from exactly the updated rows, in spool order, without a second round trip.
pub(super) async fn save_copies(
    change: &mut Change<'_>,
    version: Option<&str>,
    copies: &[CopyUpdate],
) -> sqlx::Result<()> {
    // ast-grep-ignore: owner-handwritten-query
    sqlx::query(
        "with refreshed as ( \
             update spools s set details = c.details \
             from jsonb_to_recordset($1) as c(id uuid, details jsonb, fields jsonb) \
             where s.id = c.id returning s.id, s.number, c.fields \
         ) \
         insert into spool_events (id, spool_id, kind, detail) \
         select gen_random_uuid(), id, 'details_updated', \
                jsonb_build_object('fields', fields, 'catalog_version', $2::text) \
         from refreshed where fields is not null order by number",
    )
    .bind(Json(copies))
    .bind(version)
    .execute(&mut **change)
    .await?;
    Ok(())
}
