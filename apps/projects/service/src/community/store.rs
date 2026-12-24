//! At most one current grant and one short-lived authorization per profile and service.
mod expressions;

use sea_query::{BinOper, Cond, Condition, Expr, ExprTrait, Keyword, OnConflict, Query};
use uuid::Uuid;

use super::SERVICE;
use crate::database::expressions::{epoch_seconds, now};
use crate::database::{Pool, query_pool, query_tx};

const ACCOUNTS: &str = "community_accounts";

fn account(profile: Uuid) -> Condition {
    Cond::all()
        .add(Expr::col("profile_id").eq(profile))
        .add(Expr::col("service").eq(SERVICE))
}

fn pending(profile: Uuid, hash: &[u8], now: Expr) -> Condition {
    account(profile)
        .add(Expr::col("pending_hash").eq(hash))
        .add(Expr::col("pending_until").gt(now))
}

#[derive(sqlx::FromRow)]
pub(super) struct Saved {
    pub revision: Uuid,
    pub credential: Option<Vec<u8>>,
    pub checked_at: i64,
}

pub(super) async fn read(pool: &Pool, profile: Uuid) -> Result<Option<Saved>, sqlx::Error> {
    let engine = pool.engine();
    let statement = Query::select()
        .column("revision")
        .expr_as(epoch_seconds(engine, Expr::col("checked_at")), "checked_at")
        .expr_as(
            Expr::case(
                Expr::col("expires_at").gt(epoch_seconds(engine, now(engine))),
                Expr::col("credential"),
            ),
            "credential",
        )
        .from(ACCOUNTS)
        .cond_where(account(profile))
        .and_where(Expr::col("revision").is_not_null())
        .take();
    query_pool!(pool, statement, query_as_with, fetch_optional)
}

pub(super) async fn begin(
    pool: &Pool,
    profile: Uuid,
    revision: Option<Uuid>,
    hash: &[u8],
) -> Result<bool, sqlx::Error> {
    let mut tx = pool.begin().await?;
    if revision.is_none() {
        let statement = Query::insert()
            .into_table(ACCOUNTS)
            .columns(["profile_id", "service"])
            .values([Expr::val(profile), Expr::val(SERVICE)])
            .expect("the profile and service fill both insert columns")
            .on_conflict(OnConflict::new().do_nothing().to_owned())
            .take();
        query_tx!(&mut tx, statement, query_with, execute)?;
    }
    let statement = Query::update()
        .table(ACCOUNTS)
        .value("pending_hash", hash)
        .value(
            "pending_until",
            expressions::consent_deadline(tx.engine(), tx.now()),
        )
        .value("claimed", false)
        .cond_where(account(profile))
        .and_where(Expr::col("revision").binary(BinOper::Custom("IS NOT DISTINCT FROM"), revision))
        .take();
    let result = query_tx!(&mut tx, statement, query_with, execute)?;
    tx.commit().await?;
    Ok(result.rows_affected() == 1)
}

/// Consume before exchange, including refusals. Never hold a row lock over network I/O.
pub(super) async fn claim(pool: &Pool, profile: Uuid, hash: &[u8]) -> Result<bool, sqlx::Error> {
    let statement = Query::update()
        .table(ACCOUNTS)
        .value("claimed", true)
        .cond_where(pending(profile, hash, now(pool.engine())))
        .and_where(Expr::col("claimed").not())
        .take();
    let result = query_pool!(pool, statement, query_with, execute)?;
    Ok(result.rows_affected() == 1)
}

/// A later consent or disconnect invalidates an exchange even after it started.
pub(super) async fn install(
    pool: &Pool,
    profile: Uuid,
    hash: &[u8],
    revision: Uuid,
    credential: Vec<u8>,
    expires_at: i64,
) -> Result<bool, sqlx::Error> {
    let engine = pool.engine();
    let statement = Query::update()
        .table(ACCOUNTS)
        .value("revision", revision)
        .value("credential", credential)
        .value("expires_at", expires_at)
        .value("checked_at", now(engine))
        .value("pending_hash", Keyword::Null)
        .value("pending_until", Keyword::Null)
        .value("claimed", false)
        .cond_where(pending(profile, hash, now(engine)))
        .and_where(Expr::col("claimed"))
        .and_where(Expr::val(expires_at).gt(epoch_seconds(engine, now(engine))))
        .take();
    let result = query_pool!(pool, statement, query_with, execute)?;
    Ok(result.rows_affected() == 1)
}

/// A rejected grant is forgotten, but its status remains available for reconnect.
/// An older success can never revive it or certify a replacement.
pub(super) async fn checked(
    pool: &Pool,
    profile: Uuid,
    revision: Uuid,
    expiry: Option<i64>,
) -> Result<bool, sqlx::Error> {
    let engine = pool.engine();
    let statement = Query::update()
        .table(ACCOUNTS)
        .value("checked_at", now(engine))
        .value(
            "credential",
            Expr::case(Expr::val(expiry).is_not_null(), Expr::col("credential")),
        )
        .value(
            "expires_at",
            Expr::case(
                Expr::val(expiry).is_not_null(),
                expressions::earlier_expiry(engine, expiry),
            ),
        )
        .cond_where(account(profile))
        .and_where(Expr::col("revision").eq(revision))
        .and_where(Expr::col("credential").is_not_null())
        .take();
    let result = query_pool!(pool, statement, query_with, execute)?;
    Ok(result.rows_affected() == 1)
}

pub(super) async fn disconnect(
    pool: &Pool,
    profile: Uuid,
    revision: Uuid,
) -> Result<bool, sqlx::Error> {
    let statement = Query::delete()
        .from_table(ACCOUNTS)
        .cond_where(account(profile))
        .and_where(Expr::col("revision").eq(revision))
        .take();
    let result = query_pool!(pool, statement, query_with, execute)?;
    Ok(result.rows_affected() == 1)
}
