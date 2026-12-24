use sea_query::extension::postgres::PgExpr;
use sea_query::{
    Asterisk, Expr, ExprTrait, Func, LockBehavior, LockType, Order, PostgresQueryBuilder, Query,
};
use sea_query_sqlx::SqlxBinder;
use sqlx::{AssertSqlSafe, PgPool, PgTransaction};
use uuid::Uuid;

use super::{LOCATIONS, SETTINGS, distinct_from, lock, unreferenced};
use crate::library::settings::Storage;

/// Register the deployment destination without retargeting an in-use location.
pub(crate) async fn register_deployment(
    pool: &PgPool,
    storage: &Storage,
) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin().await?;
    lock(&mut tx).await?;
    let Some(bucket) = storage.deployment_bucket() else {
        return tx.commit().await;
    };
    let digest = bucket.id.as_slice();
    let inserted = insert(&mut tx, digest).await?;
    if inserted.is_some() || reconcile(&mut tx, digest).await? {
        let (sql, args) = Query::update()
            .table(SETTINGS)
            .value(
                "default_id",
                Func::coalesce([Expr::col("default_id"), Expr::val(inserted)]),
            )
            .value("revision", Func::cust("gen_random_uuid"))
            .and_where(Expr::col("singleton"))
            .build_sqlx(PostgresQueryBuilder);
        sqlx::query_with(AssertSqlSafe(sql), args)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await
}

async fn insert(tx: &mut PgTransaction<'_>, digest: &[u8]) -> Result<Option<Uuid>, sqlx::Error> {
    // One more candidate than there are locations guarantees an unused name.
    let count = Query::select()
        .expr(Func::count(Expr::col(Asterisk)))
        .from(LOCATIONS)
        .take();
    let series = Func::cust("generate_series")
        .arg(1_i32)
        .arg(Expr::from(count).add(1_i32));
    let names = Query::select()
        .column("n")
        .expr_as(
            Expr::case(Expr::col("n").eq(1_i32), "Workshop Library")
                .finally(Expr::val("Workshop Library ").concatenate(Expr::col("n"))),
            "candidate",
        )
        .from_function(series, "n")
        .take();
    let existing = Query::select()
        .expr(1_i32)
        .from(LOCATIONS)
        .and_where(
            Expr::col("kind")
                .eq("deployment")
                .or(Expr::from(Func::lower(Expr::col("name")))
                    .eq(Func::lower(Expr::col(("names", "candidate"))))),
        )
        .take();
    let proposed = Query::select()
        .expr("deployment")
        .column("candidate")
        .expr(digest)
        .from_subquery(names, "names")
        .and_where(Expr::exists(existing).not())
        .order_by("n", Order::Asc)
        .limit(1)
        .take();
    let (sql, args) = Query::insert()
        .into_table(LOCATIONS)
        .columns(["kind", "name", "bound_destination"])
        .select_from(proposed)
        .expect("the deployment proposal supplies all three location fields")
        .returning_col("id")
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_optional(&mut **tx)
        .await
}

async fn reconcile(tx: &mut PgTransaction<'_>, digest: &[u8]) -> Result<bool, sqlx::Error> {
    // A corrected deployment with no references gets a fresh ID, invalidating
    // stale import forms instead of redirecting them.
    let (sql, args) = Query::select()
        .column("id")
        .from(LOCATIONS)
        .and_where(Expr::col("kind").eq("deployment"))
        .and_where(distinct_from("bound_destination", Expr::val(digest)))
        .lock_with_behavior(LockType::Update, LockBehavior::SkipLocked)
        .build_sqlx(PostgresQueryBuilder);
    let candidate: Option<Uuid> = sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_optional(&mut **tx)
        .await?;
    let Some(id) = candidate else {
        return Ok(false);
    };
    let (sql, args) = Query::update()
        .table(LOCATIONS)
        .value("bound_destination", digest)
        .value("revision_rules", serde_json::json!({}))
        .value("id", Func::cust("gen_random_uuid"))
        .and_where(Expr::col("id").eq(id))
        .and_where(unreferenced(id))
        .build_sqlx(PostgresQueryBuilder);
    let changed = sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(&mut **tx)
        .await?;
    Ok(changed.rows_affected() == 1)
}
