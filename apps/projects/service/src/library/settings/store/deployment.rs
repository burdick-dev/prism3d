use sea_query::{
    Asterisk, BinOper, CommonTableExpression, Expr, ExprTrait, Func, LockBehavior, LockType, Order,
    Query, UnionType, WithClause,
};
use uuid::Uuid;

use super::{LOCATIONS, SETTINGS, distinct_from, lock, unreferenced};
use crate::database::expressions::{folded, uuid};
use crate::database::{Pool, Transaction, query_tx};
use crate::library::settings::Storage;

/// Register the deployment destination without retargeting an in-use location.
pub(crate) async fn register_deployment(pool: &Pool, storage: &Storage) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin().await?;
    lock(&mut tx).await?;
    let Some(bucket) = storage.deployment_bucket() else {
        return tx.commit().await;
    };
    let digest = bucket.id.as_slice();
    let inserted = insert(&mut tx, digest).await?;
    if inserted.is_some() || reconcile(&mut tx, digest).await? {
        query_tx!(
            &mut tx,
            Query::update()
                .table(SETTINGS)
                .value(
                    "default_id",
                    Func::coalesce([Expr::col("default_id"), Expr::val(inserted)]),
                )
                .value("revision", uuid(tx.engine()))
                .and_where(Expr::col("singleton")),
            query_with,
            execute
        )?;
    }
    tx.commit().await
}

fn candidate_numbers() -> WithClause {
    // One more candidate than there are locations guarantees an unused name.
    let count = Query::select()
        .expr(Func::count(Expr::col(Asterisk)))
        .from(LOCATIONS)
        .take();
    let next = Query::select()
        .expr(Expr::col("n").add(1_i64))
        .from("candidate_numbers")
        .and_where(Expr::col("n").lte(Expr::from(count)))
        .take();
    let numbers = Query::select()
        .expr(1_i64)
        .union(UnionType::All, next)
        .take();
    WithClause::new()
        .recursive(true)
        .cte(
            CommonTableExpression::new()
                .table_name("candidate_numbers")
                .column("n")
                .query(numbers)
                .to_owned(),
        )
        .to_owned()
}

async fn insert(tx: &mut Transaction<'_>, digest: &[u8]) -> Result<Option<Uuid>, sqlx::Error> {
    let engine = tx.engine();
    let names = Query::select()
        .column("n")
        .expr_as(
            Expr::case(Expr::col("n").eq(1_i64), "Workshop Library").finally(
                Expr::val("Workshop Library ").binary(BinOper::Custom("||"), Expr::col("n")),
            ),
            "candidate",
        )
        .from("candidate_numbers")
        .take();
    let existing = Query::select()
        .expr(1_i32)
        .from(LOCATIONS)
        .and_where(Expr::col("kind").eq("deployment").or(
            folded(engine, Expr::col("name")).eq(folded(engine, Expr::col(("names", "candidate")))),
        ))
        .take();
    let proposed = Query::select()
        .expr(uuid(engine))
        .expr(tx.now())
        .expr("deployment")
        .column("candidate")
        .expr(digest)
        .from_subquery(names, "names")
        .and_where(Expr::exists(existing).not())
        .order_by("n", Order::Asc)
        .limit(1)
        .take();
    query_tx!(
        tx,
        Query::insert()
            .with_cte(candidate_numbers())
            .into_table(LOCATIONS)
            .columns(["id", "created_at", "kind", "name", "bound_destination"])
            .select_from(proposed)
            .expect("the deployment proposal supplies all five location fields")
            .returning_col("id"),
        query_scalar_with,
        fetch_optional
    )
}

async fn reconcile(tx: &mut Transaction<'_>, digest: &[u8]) -> Result<bool, sqlx::Error> {
    // A corrected deployment with no references gets a fresh ID, invalidating
    // stale import forms instead of redirecting them.
    let candidate: Option<Uuid> = query_tx!(
        tx,
        Query::select()
            .column("id")
            .from(LOCATIONS)
            .and_where(Expr::col("kind").eq("deployment"))
            .and_where(distinct_from(
                Expr::col("bound_destination"),
                Expr::val(digest)
            ))
            .lock_with_behavior(LockType::Update, LockBehavior::SkipLocked),
        query_scalar_with,
        fetch_optional
    )?;
    let Some(id) = candidate else {
        return Ok(false);
    };
    if tx.location_pinned(id) {
        return Ok(false);
    }
    let changed = query_tx!(
        tx,
        Query::update()
            .table(LOCATIONS)
            .value("bound_destination", digest)
            .value("revision_rules", serde_json::json!({}))
            .value("id", uuid(tx.engine()))
            .and_where(Expr::col("id").eq(id))
            .and_where(unreferenced(id)),
        query_with,
        execute
    )?;
    Ok(changed.rows_affected() == 1)
}
