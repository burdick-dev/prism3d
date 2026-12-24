use prism3d_contracts::{
    filament::{
        ledger_v1::{Charge, UsageKey},
        stock_v1::Mass,
    },
    machines::usage_v1::{FeedId, UsageOutcome, UsageRevision},
};
use rust_decimal::Decimal;
use sea_query::{
    Asterisk, Expr, ExprTrait, Func, JoinType, LockType, OnConflict, Order, PostgresQueryBuilder,
    Query,
};
use sea_query_sqlx::SqlxBinder;
use sqlx::AssertSqlSafe;
use uuid::Uuid;

use super::{Payload, Print, grams};
use crate::{
    database::{Engine, Stored, Transaction, query_tx},
    history::Change,
    machines::Evidence,
    printer_places,
};

const PRINTS: &str = "spool_prints";
const RECONCILE: &str = "filament_usage_reconcile";
const REMAINING: &str = "remaining_weight_grams";
const JOB_POSITION: [&str; 3] = ["job_id", "holder", "position"];
const ATTRIBUTION: [&str; 11] = [
    "spool_id",
    "grams",
    "taken",
    "charged_net_grams",
    "usage_source",
    "usage_fact",
    "usage_evidence",
    "attribution_revision",
    "attribution_gap",
    "settled",
    "usage_at",
];

/// Serialize receiver updates, deletion/replacement and human attribution.
pub(crate) async fn lock(tx: &mut Change<'_>) -> sqlx::Result<()> {
    // BEGIN IMMEDIATE already serializes SQLite usage changes.
    let Transaction::Postgres(tx) = tx else {
        return Ok(());
    };
    let key = Func::cust("hashtext").arg("filament: print usage");
    let (sql, args) = Query::select()
        .expr(Func::cust("pg_advisory_xact_lock").arg(key))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

pub(crate) async fn history_verified(tx: &mut Change<'_>) -> sqlx::Result<bool> {
    let statement = Query::select()
        .expr(Expr::col("receipts_fenced").not())
        .from("filament_inventory_history")
        .take();
    query_tx!(tx, statement, query_scalar_with, fetch_one)
}

fn usage_key(key: UsageKey) -> Expr {
    Expr::col("usage_source")
        .eq(Uuid::from(key.source))
        .and(Expr::col("usage_fact").eq(Uuid::from(key.fact)))
}

pub(crate) async fn find(tx: &mut Change<'_>, key: UsageKey) -> sqlx::Result<Option<Print>> {
    let statement = Query::select()
        .column(Asterisk)
        .from(PRINTS)
        .and_where(usage_key(key))
        .take();
    query_tx!(tx, statement, query_as_with, fetch_optional)
}

pub(super) async fn find_for_job(
    tx: &mut Change<'_>,
    job: Uuid,
    holder: &str,
    position: i32,
) -> sqlx::Result<Option<Print>> {
    let statement = Query::select()
        .column(Asterisk)
        .from(PRINTS)
        .and_where(Expr::col("job_id").eq(job))
        .and_where(Expr::col("holder").eq(holder))
        .and_where(Expr::col("position").eq(position))
        .take();
    query_tx!(tx, statement, query_as_with, fetch_optional)
}

pub(super) async fn pending_reconciliation(
    tx: &mut Change<'_>,
    batch: u16,
) -> sqlx::Result<Vec<Print>> {
    let statement = Query::select()
        .column(("p", Asterisk))
        .from_as(PRINTS, "p")
        .join_as(
            JoinType::InnerJoin,
            RECONCILE,
            "q",
            Expr::col(("p", "usage_source"))
                .equals(("q", "usage_source"))
                .and(Expr::col(("p", "usage_fact")).equals(("q", "usage_fact"))),
        )
        .order_by_columns(
            ["created_at", "job_id", "holder", "position"]
                .map(|column| (("p", column), Order::Asc)),
        )
        .limit(u64::from(batch))
        .take();
    query_tx!(tx, statement, query_as_with, fetch_all)
}

pub(super) async fn finish_reconciliation(tx: &mut Change<'_>, key: UsageKey) -> sqlx::Result<()> {
    let statement = Query::delete()
        .from_table(RECONCILE)
        .and_where(usage_key(key))
        .take();
    query_tx!(tx, statement, query_with, execute)?;
    Ok(())
}

pub(super) async fn lock_stock(
    tx: &mut Change<'_>,
    spool: Uuid,
    retained: bool,
) -> sqlx::Result<Option<(Decimal, Decimal)>> {
    let available = Expr::col("on_order")
        .not()
        .and(Expr::col("removed_at").is_null())
        .and(Expr::col("archived_at").is_null());
    let mut statement = Query::select();
    statement
        .columns(["starting_weight_grams", REMAINING])
        .from("spools")
        .and_where(Expr::col("id").eq(spool))
        .and_where(available.or(retained));
    if tx.engine() == Engine::Postgres {
        statement.lock(LockType::Update);
    }
    let weights: Option<(Stored<Decimal>, Stored<Decimal>)> =
        query_tx!(tx, statement, query_as_with, fetch_optional)?;
    Ok(weights.map(|(starting, remaining)| (starting.0, remaining.0)))
}

pub(super) async fn adjust_stock(
    tx: &mut Change<'_>,
    spool: Uuid,
    delta: Decimal,
) -> sqlx::Result<()> {
    let balance = Expr::col(REMAINING).add(delta);
    let balance = match tx.engine() {
        Engine::Postgres => balance,
        // Match the PostgreSQL column's milligram precision after SQLite REAL arithmetic.
        Engine::Sqlite => Func::cust("round").arg(balance).arg(3_i32).into(),
    };
    let statement = Query::update()
        .table("spools")
        .and_where(Expr::col("id").eq(spool))
        .value(REMAINING, balance)
        .take();
    query_tx!(tx, statement, query_with, execute)?;
    Ok(())
}

pub(super) async fn save(
    tx: &mut Change<'_>,
    source: FeedId,
    fact: &UsageRevision,
    charge: Option<Charge>,
    evidence: Evidence,
) -> sqlx::Result<()> {
    let payload = serde_json::to_value(Payload::from(fact))
        .map_err(|error| sqlx::Error::Encode(Box::new(error)))?;
    let revision = match tx.engine() {
        Engine::Postgres => Func::cust("gen_random_uuid").into(),
        Engine::Sqlite => Expr::val(Uuid::new_v4()),
    };
    let statement = Query::insert()
        .into_table(PRINTS)
        .columns(JOB_POSITION.into_iter().chain(ATTRIBUTION))
        .values([
            Expr::val(Uuid::from(fact.job_id)),
            Expr::val(fact.position.holder.as_ref()),
            Expr::val(printer_places::number(fact.position.slot.get())?),
            Expr::val(charge.map(|charge| Uuid::from(charge.spool()))),
            Expr::val(charge.and_then(Charge::reported).map(grams)),
            Expr::val(charge.map_or(Decimal::ZERO, |charge| grams(charge.deducted()))),
            Expr::val(charge.map(|charge| grams(Mass(charge.original_net_milligrams().get())))),
            Expr::val(Uuid::from(source)),
            Expr::val(Uuid::from(fact.fact_id)),
            Expr::val(payload),
            revision,
            Expr::val(evidence.gap()),
            Expr::val(fact.outcome != UsageOutcome::InProgress),
            Expr::val(fact.occupancy_observed_at),
        ])
        .expect("each stored attribution column has one value")
        .on_conflict(
            OnConflict::columns(JOB_POSITION)
                .update_columns(ATTRIBUTION)
                .to_owned(),
        )
        .take();
    query_tx!(tx, statement, query_with, execute)?;
    Ok(())
}
