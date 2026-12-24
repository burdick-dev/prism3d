//! The Machines settings-key check still runs on its caller's PostgreSQL connection.

use prism3d_host_db::{Pool, Transaction};
use sea_query::{LockType, PostgresQueryBuilder};
use sea_query_sqlx::SqlxBinder;
use sqlx::{AssertSqlSafe, PgConnection, PgPool};

use super::{SettingsKey, check_value, checked_using, insert_check, keeps_host_keys};

/// Check or adopt the Machines key, with credential cleanup on the same transaction.
/// A false approval rolls back the change and all cleanup.
///
/// # Errors
/// Returns the database error if the check, callback or adoption fails.
pub async fn checked_with(
    pool: &PgPool,
    key: Option<SettingsKey>,
    replace: bool,
    approve_change: impl AsyncFnOnce(&mut PgConnection, &SettingsKey, bool) -> sqlx::Result<bool>,
) -> sqlx::Result<Option<SettingsKey>> {
    let pool = Pool::Postgres(pool.clone());
    checked_using(
        &pool,
        key,
        replace,
        async |change: &mut Transaction<'_>, key: &SettingsKey, replace| {
            approve_change(machines_connection(change)?, key, replace).await
        },
    )
    .await
}

fn machines_connection<'a>(change: &'a mut Transaction<'_>) -> sqlx::Result<&'a mut PgConnection> {
    match change {
        Transaction::Postgres(tx) => Ok(tx),
        Transaction::Sqlite(..) => Err(sqlx::Error::Protocol(
            "the Machines key check requires PostgreSQL".into(),
        )),
    }
}

/// Whether the given key can seal credentials in the Machines database.
///
/// # Errors
/// Returns the database error if the check cannot be read.
pub async fn keeps_keys(pool: &PgPool, key: &SettingsKey) -> sqlx::Result<bool> {
    keeps_host_keys(&Pool::Postgres(pool.clone()), key).await
}

/// Holds and checks the Machines key on the caller's existing write transaction.
///
/// # Errors
/// Returns the database error if the check cannot be stored or read.
pub async fn still_current(change: &mut PgConnection, key: &SettingsKey) -> sqlx::Result<bool> {
    if let Some(sealed) = key.seal_check() {
        let (sql, args) = insert_check(sealed).build_sqlx(PostgresQueryBuilder);
        sqlx::query_with(AssertSqlSafe(sql), args)
            .execute(&mut *change)
            .await?;
    }
    let (sql, args) = check_value()
        .lock(LockType::Share)
        .build_sqlx(PostgresQueryBuilder);
    let stored: Vec<u8> = sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_one(change)
        .await?;
    Ok(key.opens_check(&stored))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_host_sqlite_transaction_cannot_run_machines_key_cleanup() -> sqlx::Result<()> {
        let host = test_support::HostDatabase::start_sqlite().await;
        let mut change = host.pool.begin().await?;
        assert!(matches!(
            machines_connection(&mut change),
            Err(sqlx::Error::Protocol(_))
        ));
        change.rollback().await
    }
}
