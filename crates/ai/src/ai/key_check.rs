//! Whether the deployment's settings key is the one saved provider keys were sealed with. A lost key
//! file replaced by a new one must not seal new keys while the old ones wait for the old file: a
//! restored file would then leave the new ones unreadable. The check is made at start, and again by
//! every save that seals a key, so a process still holding another key seals nothing.

use prism3d_host_db::{Pool, Transaction, query_pool, query_tx};
use sea_query::{Expr, ExprTrait, InsertStatement, LockType, OnConflict, Query, SelectStatement};
use uuid::Uuid;

use super::provider::Kind;
use super::store::{PROVIDERS, known_kind};
use super::vault::Bound;
use super::vault::SettingsKey;

mod postgres;
pub use postgres::{checked_with, keeps_keys, still_current};

const KEY_CHECK: &str = "ai_settings_key_check";

/// Keep each cleanup statement under the SQLite bind limit, even on large installations.
const CLEANUP_BATCH: usize = 256;

/// The settings key to seal with, if any. One that is not the key saved keys were sealed with is
/// refused, and logged, unless `replace` says to adopt it: the operator has lost the old key for
/// good, so the providers it sealed keys for are removed and connected again. PostgreSQL holds the
/// check value's row; SQLite reserves the writer. No credential can be saved between the decision,
/// cleanup and adoption.
///
/// # Errors
/// Returns a database error if the check or cleanup fails, without adopting the key.
pub async fn checked(
    pool: &Pool,
    key: Option<SettingsKey>,
    replace: bool,
) -> Result<Option<SettingsKey>, sqlx::Error> {
    checked_using(pool, key, replace, approve_ai_change).await
}

async fn checked_using(
    pool: &Pool,
    key: Option<SettingsKey>,
    replace: bool,
    approve_change: impl AsyncFnOnce(&mut Transaction<'_>, &SettingsKey, bool) -> sqlx::Result<bool>,
) -> Result<Option<SettingsKey>, sqlx::Error> {
    let Some(key) = key else {
        return Ok(None);
    };
    let mut change = pool.begin().await?;
    if claim(&mut change, &key).await? {
        change.commit().await?;
        return Ok(Some(key));
    }
    if !approve_change(&mut change, &key, replace).await? {
        tracing::error!(
            "PRISM3D_SETTINGS_KEY_FILE does not match saved credentials. Restore that file, \
             or set PRISM3D_SETTINGS_KEY_REPLACE=true to remove affected connections. \
             Until then no new key is saved."
        );
        change.rollback().await?;
        return Ok(None);
    }
    adopt(&mut change, &key).await?;
    change.commit().await?;
    Ok(Some(key))
}

/// Locks the check value's row, putting in `key`'s when there is none, and answers whether `key`
/// opens it.
async fn claim(change: &mut Transaction<'_>, key: &SettingsKey) -> Result<bool, sqlx::Error> {
    ensure_check(change, seal_check(key)?).await?;
    opens_held_check(change, key, LockType::Update).await
}

fn seal_check(key: &SettingsKey) -> sqlx::Result<Vec<u8>> {
    key.seal_check()
        .ok_or_else(|| sqlx::Error::Protocol("sealing the settings key check failed".into()))
}

async fn ensure_check(change: &mut Transaction<'_>, sealed: Vec<u8>) -> Result<(), sqlx::Error> {
    query_tx!(change, insert_check(sealed), query_with, execute).map(drop)
}

fn insert_check(sealed: Vec<u8>) -> InsertStatement {
    Query::insert()
        .into_table(KEY_CHECK)
        .columns(["sealed"])
        .values_panic([sealed.into()])
        .on_conflict(OnConflict::column("only_row").do_nothing().to_owned())
        .take()
}

fn check_value() -> SelectStatement {
    Query::select().column("sealed").from(KEY_CHECK).take()
}

async fn keys_saved(change: &mut Transaction<'_>) -> Result<bool, sqlx::Error> {
    let saved = Query::select()
        .expr(1)
        .from(PROVIDERS)
        .and_where(Expr::col("sealed_key").is_not_null())
        .take();
    let statement = Query::select().expr(Expr::exists(saved)).take();
    query_tx!(change, statement, query_scalar_with, fetch_one)
}

async fn approve_ai_change(
    change: &mut Transaction<'_>,
    key: &SettingsKey,
    replace: bool,
) -> Result<bool, sqlx::Error> {
    if !replace && keys_saved(change).await? {
        return Ok(false);
    }
    let lost = unopened(change, key).await?;
    if !lost.is_empty() {
        tracing::warn!(
            "removing {} AI providers whose keys were sealed with another settings key",
            lost.len()
        );
    }
    for batch in lost.chunks(CLEANUP_BATCH) {
        let statement = Query::delete()
            .from_table(PROVIDERS)
            .and_where(Expr::col("id").is_in(batch.iter().copied()))
            .take();
        query_tx!(&mut *change, statement, query_with, execute)?;
    }
    Ok(true)
}

async fn adopt(change: &mut Transaction<'_>, key: &SettingsKey) -> Result<(), sqlx::Error> {
    let statement = Query::update()
        .table(KEY_CHECK)
        .value("sealed", seal_check(key)?)
        .take();
    query_tx!(change, statement, query_with, execute).map(drop)
}

/// The saved providers whose key `key` does not open.
async fn unopened(
    change: &mut Transaction<'_>,
    key: &SettingsKey,
) -> Result<Vec<Uuid>, sqlx::Error> {
    let statement = Query::select()
        .columns(["id", "owner_id", "kind", "sealed_key"])
        .from(PROVIDERS)
        .and_where(Expr::col("sealed_key").is_not_null())
        .and_where(known_kind("kind"))
        .lock(LockType::Update)
        .take();
    let saved: Vec<(Uuid, Option<Uuid>, Kind, Vec<u8>)> =
        query_tx!(change, statement, query_as_with, fetch_all)?;
    Ok(saved
        .into_iter()
        .filter(|&(id, owner, kind, ref sealed)| {
            key.open(Bound { id, owner, kind }, sealed).is_none()
        })
        .map(|(id, ..)| id)
        .collect())
}

/// Whether `key` may seal a key now: it is the one the database names, or none is named yet.
pub(super) async fn keeps_host_keys(pool: &Pool, key: &SettingsKey) -> Result<bool, sqlx::Error> {
    let stored: Option<Vec<u8>> =
        query_pool!(pool, check_value(), query_scalar_with, fetch_optional)?;
    Ok(stored.is_none_or(|stored| key.opens_check(&stored)))
}

/// Whether `key` is still the one the database names, checked inside a save. The first save on a
/// database with no check value yet makes `key` the one.
pub(super) async fn still_current_host(
    change: &mut Transaction<'_>,
    key: &SettingsKey,
) -> Result<bool, sqlx::Error> {
    if let Some(sealed) = key.seal_check() {
        ensure_check(change, sealed).await?;
    }
    opens_held_check(change, key, LockType::Share).await
}

async fn opens_held_check(
    change: &mut Transaction<'_>,
    key: &SettingsKey,
    lock: LockType,
) -> sqlx::Result<bool> {
    let statement = check_value().lock(lock).take();
    let stored: Vec<u8> = query_tx!(change, statement, query_scalar_with, fetch_one)?;
    Ok(key.opens_check(&stored))
}

#[cfg(test)]
mod tests;
