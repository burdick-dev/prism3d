//! Catalog copy refresh. PostgreSQL keeps the advisory lock and bulk JSON update in this store.

use sea_query::{
    BinOper, Expr, ExprTrait, Func, LockType, Order, PostgresQueryBuilder, Query,
    extension::postgres::PgExpr,
};
use sea_query_sqlx::SqlxBinder;
use serde_json::json;
use sqlx::{AssertSqlSafe, types::Json};

use super::{CopyUpdate, Linked};
use crate::{
    database::{Engine, Transaction, query_tx},
    history::{self, Change},
};

// The same key for every instance so simultaneous startups refresh in turn.
const REFRESH_LOCK: i64 = 0x5350_4f4f_4c43_4f50;

pub(super) async fn lock_refresh(change: &mut Change<'_>) -> sqlx::Result<()> {
    // BEGIN IMMEDIATE already serializes SQLite refreshes.
    let Transaction::Postgres(change) = change else {
        return Ok(());
    };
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
    let engine = change.engine();
    let (saved_version, real) = match engine {
        Engine::Postgres => (
            Expr::col("details").cast_json_field("catalog_version"),
            "float8",
        ),
        Engine::Sqlite => (
            Expr::cust("json_extract(details, '$.catalog_version')"),
            "real",
        ),
    };
    let mut statement = Query::select();
    statement
        .columns(["id", "catalog_id", "details", "bought_as"])
        .expr_as(
            Func::cast_as(Expr::col("starting_weight_grams"), real),
            "starting",
        )
        .from("spools")
        .and_where(Expr::col("catalog_id").is_not_null())
        .and_where(
            Expr::col("details")
                .is_null()
                .or(saved_version.binary(BinOper::Custom("IS DISTINCT FROM"), version)),
        )
        .order_by("number", Order::Asc);
    if engine == Engine::Postgres {
        statement.lock(LockType::Update);
    }
    query_tx!(change, statement, query_as_with, fetch_all)
}

/// Keep the PostgreSQL recordset expansion and data-modifying CTE together: history is written
/// from exactly the updated rows, in spool order, without a second round trip.
pub(super) async fn save_copies(
    change: &mut Change<'_>,
    version: Option<&str>,
    copies: &[CopyUpdate],
) -> sqlx::Result<()> {
    let Transaction::Postgres(pg) = change else {
        return save_sqlite_copies(change, version, copies).await;
    };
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
    .execute(&mut **pg)
    .await?;
    Ok(())
}

async fn save_sqlite_copies(
    change: &mut Change<'_>,
    version: Option<&str>,
    copies: &[CopyUpdate],
) -> sqlx::Result<()> {
    // The locked selection supplied these copies in spool order. Write history
    // only for a changed copy whose spool was actually updated.
    for copy in copies {
        let details = serde_json::to_value(&copy.details)
            .map_err(|error| sqlx::Error::Encode(Box::new(error)))?;
        let statement = Query::update()
            .table("spools")
            .value("details", details)
            .and_where(Expr::col("id").eq(copy.id))
            .take();
        let changed = query_tx!(change, statement, query_with, execute)?;
        if let Some(fields) = &copy.fields
            && changed.rows_affected() > 0
        {
            history::record(
                change,
                copy.id,
                "details_updated",
                json!({ "fields": fields, "catalog_version": version }),
            )
            .await?;
        }
    }
    Ok(())
}
