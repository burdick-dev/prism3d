use sea_query::{Expr, ExprTrait, Func, Query};
use uuid::Uuid;

use super::{Policy, Threshold};
use crate::database::{Pool, Transaction, query_pool, query_tx};

pub(super) async fn read(pool: &Pool) -> sqlx::Result<Policy> {
    let statement = Query::select()
        .expr(Func::cast_as(Expr::col("threshold"), "text"))
        .column("revision")
        .from("print_recording_policy")
        .and_where(Expr::col("singleton"))
        .take();
    decode(query_pool!(pool, statement, query_as_with, fetch_one)?)
}

pub(super) async fn save(tx: &mut Transaction<'_>, policy: Policy) -> sqlx::Result<Option<Policy>> {
    let statement = Query::update()
        .table("print_recording_policy")
        .value("threshold", policy.threshold.expression(tx.engine()))
        .value("revision", Uuid::new_v4())
        .and_where(Expr::col("singleton"))
        .and_where(Expr::col("revision").eq(policy.revision))
        .returning(Query::returning().exprs([
            Expr::from(Func::cast_as(Expr::col("threshold"), "text")),
            Expr::col("revision"),
        ]))
        .take();
    query_tx!(tx, statement, query_as_with, fetch_optional)?
        .map(decode)
        .transpose()
}

fn decode((threshold, revision): (String, Uuid)) -> sqlx::Result<Policy> {
    Ok(Policy {
        threshold: Threshold::decode(&threshold)?,
        revision,
    })
}
