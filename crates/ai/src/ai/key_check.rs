//! Whether the deployment's settings key is the one saved provider keys were sealed with. A lost key
//! file replaced by a new one must not seal new keys while the old ones wait for the old file: a
//! restored file would then leave the new ones unreadable. The check is made at start, and again by
//! every save that seals a key, so a process still holding another key seals nothing.

use sea_query::extension::postgres::PgFunc;
use sea_query::{
    Expr, ExprTrait, LockType, OnConflict, PostgresQueryBuilder, Query, SelectStatement,
};
use sea_query_sqlx::SqlxBinder;
use sqlx::{AssertSqlSafe, PgConnection, PgPool};
use uuid::Uuid;

use super::provider::Kind;
use super::store::{PROVIDERS, known_kind};
use super::vault::Bound;
use super::vault::SettingsKey;

const KEY_CHECK: &str = "ai_settings_key_check";

/// The settings key to seal with, if any. One that is not the key saved keys were sealed with is
/// refused, and logged, unless `replace` says to adopt it: the operator has lost the old key for
/// good, so the providers it sealed keys for are removed and connected again. The decision and the
/// adoption hold the check value's row, which every save that seals a key reads with a share lock,
/// so no key is saved between them.
pub async fn checked(
    pool: &PgPool,
    key: Option<SettingsKey>,
    replace: bool,
) -> Result<Option<SettingsKey>, sqlx::Error> {
    checked_with(pool, key, replace, approve_ai_change).await
}

/// The owner approves a key change and clears affected credentials in the
/// same local transaction as adoption. Returning
/// false refuses the change and rolls back all cleanup.
pub async fn checked_with(
    pool: &PgPool,
    key: Option<SettingsKey>,
    replace: bool,
    approve_change: impl AsyncFnOnce(&mut PgConnection, &SettingsKey, bool) -> Result<bool, sqlx::Error>,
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
        return Ok(None);
    }
    adopt(&mut change, &key).await?;
    change.commit().await?;
    Ok(Some(key))
}

/// Locks the check value's row, putting in `key`'s when there is none, and answers whether `key`
/// opens it.
async fn claim(change: &mut PgConnection, key: &SettingsKey) -> Result<bool, sqlx::Error> {
    let sealed = key
        .seal_check()
        .ok_or_else(|| sqlx::Error::Protocol("sealing the settings key check failed".into()))?;
    ensure_check(change, sealed).await?;
    let (sql, args) = check_value()
        .lock(LockType::Update)
        .build_sqlx(PostgresQueryBuilder);
    let stored: Vec<u8> = sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_one(change)
        .await?;
    Ok(key.opens_check(&stored))
}

async fn ensure_check(change: &mut PgConnection, sealed: Vec<u8>) -> Result<(), sqlx::Error> {
    let (sql, args) = Query::insert()
        .into_table(KEY_CHECK)
        .columns(["sealed"])
        .values_panic([sealed.into()])
        .on_conflict(OnConflict::column("only_row").do_nothing().to_owned())
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(change)
        .await
        .map(drop)
}

fn check_value() -> SelectStatement {
    Query::select().column("sealed").from(KEY_CHECK).take()
}

async fn keys_saved(change: &mut PgConnection) -> Result<bool, sqlx::Error> {
    let saved = Query::select()
        .expr(1)
        .from(PROVIDERS)
        .and_where(Expr::col("sealed_key").is_not_null())
        .take();
    let (sql, args) = Query::select()
        .expr(Expr::exists(saved))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_one(change)
        .await
}

async fn approve_ai_change(
    change: &mut PgConnection,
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
    let (sql, args) = Query::delete()
        .from_table(PROVIDERS)
        .and_where(Expr::col("id").eq(PgFunc::any(lost)))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(change)
        .await?;
    Ok(true)
}

async fn adopt(change: &mut PgConnection, key: &SettingsKey) -> Result<(), sqlx::Error> {
    let sealed = key
        .seal_check()
        .ok_or_else(|| sqlx::Error::Protocol("sealing the settings key check failed".into()))?;
    let (sql, args) = Query::update()
        .table(KEY_CHECK)
        .value("sealed", sealed)
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(change)
        .await?;
    Ok(())
}

/// The saved providers whose key `key` does not open.
async fn unopened(change: &mut PgConnection, key: &SettingsKey) -> Result<Vec<Uuid>, sqlx::Error> {
    let (sql, args) = Query::select()
        .columns(["id", "owner_id", "kind", "sealed_key"])
        .from(PROVIDERS)
        .and_where(Expr::col("sealed_key").is_not_null())
        .and_where(known_kind("kind"))
        .lock(LockType::Update)
        .build_sqlx(PostgresQueryBuilder);
    let saved: Vec<(Uuid, Option<Uuid>, Kind, Vec<u8>)> =
        sqlx::query_as_with(AssertSqlSafe(sql), args)
            .fetch_all(change)
            .await?;
    Ok(saved
        .into_iter()
        .filter(|&(id, owner, kind, ref sealed)| {
            key.open(Bound { id, owner, kind }, sealed).is_none()
        })
        .map(|(id, ..)| id)
        .collect())
}

/// Whether `key` may seal a key now: it is the one the database names, or none is named yet.
pub async fn keeps_keys(pool: &PgPool, key: &SettingsKey) -> Result<bool, sqlx::Error> {
    let (sql, args) = check_value().build_sqlx(PostgresQueryBuilder);
    let stored: Option<Vec<u8>> = sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_optional(pool)
        .await?;
    Ok(stored.is_none_or(|stored| key.opens_check(&stored)))
}

/// Whether `key` is still the one the database names, checked inside a save. The first save on a
/// database with no check value yet makes `key` the one.
pub async fn still_current(
    change: &mut PgConnection,
    key: &SettingsKey,
) -> Result<bool, sqlx::Error> {
    if let Some(sealed) = key.seal_check() {
        ensure_check(change, sealed).await?;
    }
    let (sql, args) = check_value()
        .lock(LockType::Share)
        .build_sqlx(PostgresQueryBuilder);
    let stored: Vec<u8> = sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_one(change)
        .await?;
    Ok(key.opens_check(&stored))
}
