//! Validate the deployment key against the Prusa grants stored by Machines.
//! No Host executor is used, including during credential recovery.

use printer_service::{
    database::{Pool, Transaction, expressions},
    query_pool, query_tx,
};
use sea_query::{LockType, OnConflict, Query, SelectStatement};

use crate::SettingsKey;

const KEY_CHECK: &str = "ai_settings_key_check";

/// Check or adopt the key used to seal Machines credentials.
///
/// # Errors
/// Returns the database error without adopting a key if the check, cleanup, or
/// adoption fails.
pub async fn checked_settings_key(
    pool: &Pool,
    key: Option<SettingsKey>,
    replace: bool,
) -> sqlx::Result<Option<SettingsKey>> {
    let Some(key) = key else {
        return Ok(None);
    };
    let mut change = pool.begin().await?;
    let sealed = key
        .seal_check()
        .ok_or_else(|| sqlx::Error::Protocol("sealing the settings key check failed".into()))?;
    ensure_check(&mut change, sealed).await?;
    if !opens_held_check(&mut change, &key, LockType::Update).await? {
        if !crate::prusa::approve_key_change(&mut change, &key, replace).await? {
            tracing::error!(
                "PRISM3D_SETTINGS_KEY_FILE does not match saved credentials. Restore that file, \
                 or set PRISM3D_SETTINGS_KEY_REPLACE=true to remove affected connections. \
                 Until then no new key is saved."
            );
            change.rollback().await?;
            return Ok(None);
        }
        let sealed = key
            .seal_check()
            .ok_or_else(|| sqlx::Error::Protocol("sealing the settings key check failed".into()))?;
        let statement = Query::update()
            .table(KEY_CHECK)
            .value("sealed", sealed)
            .take();
        query_tx!(&mut change, statement, query_with, execute)?;
    }
    change.commit().await?;
    Ok(Some(key))
}

pub(super) async fn keeps_keys(pool: &Pool, key: &SettingsKey) -> sqlx::Result<bool> {
    let stored: Option<Vec<u8>> =
        query_pool!(pool, check_value(), query_scalar_with, fetch_optional)?;
    Ok(stored.is_none_or(|value| key.opens_check(&value)))
}

pub(super) async fn still_current(
    change: &mut Transaction<'_>,
    key: &SettingsKey,
) -> sqlx::Result<bool> {
    if let Some(sealed) = key.seal_check() {
        ensure_check(change, sealed).await?;
    }
    opens_held_check(change, key, LockType::Share).await
}

async fn ensure_check(change: &mut Transaction<'_>, sealed: Vec<u8>) -> sqlx::Result<()> {
    let statement = Query::insert()
        .into_table(KEY_CHECK)
        .columns(["sealed"])
        .values_panic([sealed.into()])
        .on_conflict(OnConflict::column("only_row").do_nothing().to_owned())
        .take();
    query_tx!(change, statement, query_with, execute).map(drop)
}

fn check_value() -> SelectStatement {
    Query::select().from(KEY_CHECK).column("sealed").take()
}

async fn opens_held_check(
    change: &mut Transaction<'_>,
    key: &SettingsKey,
    lock: LockType,
) -> sqlx::Result<bool> {
    let mut statement = check_value();
    expressions::lock(&mut statement, change.engine(), lock);
    let stored: Vec<u8> = query_tx!(change, statement, query_scalar_with, fetch_one)?;
    Ok(key.opens_check(&stored))
}
