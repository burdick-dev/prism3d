use std::sync::Arc;

use chrono::{DateTime, Utc};
use sqlx::{Postgres, Sqlite};
use tokio::sync::OwnedMutexGuard;
use uuid::Uuid;

use super::{Engine, Pool, SqliteOwner, expressions, reservations::LocationPin};

pub(crate) enum Transaction<'a> {
    Postgres(sqlx::Transaction<'a, Postgres>),
    Sqlite(LocalTransaction<'a>),
}

pub(crate) struct LocalTransaction<'a> {
    active: Option<sqlx::Transaction<'a, Sqlite>>,
    owner: SqliteOwner,
    started: DateTime<Utc>,
    writer: Option<OwnedMutexGuard<()>>,
    pins: Vec<LocationPin>,
}

impl Pool {
    /// Reserve the SQLite writer before reading preconditions. PostgreSQL
    /// keeps the existing locks at individual operations.
    pub(crate) async fn begin(&self) -> sqlx::Result<Transaction<'static>> {
        match self {
            Self::Postgres(pool) => pool.begin().await.map(Transaction::Postgres),
            Self::Sqlite(owner) => {
                let writer = Arc::clone(&owner.writer).lock_owned().await;
                let active = owner.pool.begin_with("BEGIN IMMEDIATE").await?;
                Ok(Transaction::local(owner, active, Some(writer)))
            }
        }
    }

    /// Background cleanup skips a busy writer instead of queuing behind its I/O.
    pub(crate) async fn try_begin(&self) -> sqlx::Result<Option<Transaction<'static>>> {
        match self {
            Self::Postgres(pool) => pool.begin().await.map(Transaction::Postgres).map(Some),
            Self::Sqlite(owner) => {
                let Ok(writer) = Arc::clone(&owner.writer).try_lock_owned() else {
                    return Ok(None);
                };
                match owner.pool.begin_with("BEGIN IMMEDIATE").await {
                    Ok(active) => Ok(Some(Transaction::local(owner, active, Some(writer)))),
                    Err(error) if sqlite_busy(&error) => Ok(None),
                    Err(error) => Err(error),
                }
            }
        }
    }

    /// Read several related statements from the same snapshot.
    pub(crate) async fn read(&self) -> sqlx::Result<Transaction<'static>> {
        match self {
            Self::Postgres(pool) => {
                let mut tx = pool.begin().await?;
                // ast-grep-ignore: owner-handwritten-query
                sqlx::query("set transaction isolation level repeatable read, read only")
                    .execute(&mut *tx)
                    .await?;
                Ok(Transaction::Postgres(tx))
            }
            Self::Sqlite(owner) => {
                let active = owner.pool.begin().await?;
                Ok(Transaction::local(owner, active, None))
            }
        }
    }
}

fn sqlite_busy(error: &sqlx::Error) -> bool {
    error
        .as_database_error()
        .and_then(|error| error.code())
        .and_then(|code| code.parse::<u32>().ok())
        .is_some_and(|code| code & 0xff == 5)
}

impl<'a> Transaction<'a> {
    fn local(
        owner: &SqliteOwner,
        active: sqlx::Transaction<'a, Sqlite>,
        writer: Option<OwnedMutexGuard<()>>,
    ) -> Self {
        Self::Sqlite(LocalTransaction {
            active: Some(active),
            owner: owner.clone(),
            started: Utc::now(),
            writer,
            pins: Vec::new(),
        })
    }

    pub(crate) const fn engine(&self) -> Engine {
        match self {
            Self::Postgres(_) => Engine::Postgres,
            Self::Sqlite(_) => Engine::Sqlite,
        }
    }

    /// PostgreSQL's `now()` stays fixed inside a transaction.
    pub(crate) fn now(&self) -> sea_query::Expr {
        match self {
            Self::Postgres(_) => expressions::now(Engine::Postgres),
            Self::Sqlite(tx) => sea_query::Expr::val(tx.started),
        }
    }

    pub(crate) fn after_hours(&self, hours: i32) -> sea_query::Expr {
        match self {
            Self::Postgres(_) => expressions::after_hours(Engine::Postgres, hours),
            Self::Sqlite(tx) => {
                sea_query::Expr::val(tx.started + chrono::TimeDelta::hours(i64::from(hours)))
            }
        }
    }

    /// Keep a preflight location alive until publication/rollback. This has
    /// the lifetime of PostgreSQL's FOR KEY SHARE, including across byte I/O.
    pub(crate) fn pin_location(&mut self, location: Uuid) {
        if let Self::Sqlite(tx) = self {
            tx.pins.push(tx.owner.reservations.pin(location));
        }
    }

    /// Check under the writer reservation before deleting from a location or removing it.
    pub(crate) fn location_pinned(&self, location: Uuid) -> bool {
        match self {
            Self::Postgres(_) => false,
            Self::Sqlite(tx) => tx.owner.reservations.pinned(location),
        }
    }

    /// Run durable bookkeeping and byte I/O after preflight but before any
    /// transactional metadata writes. PostgreSQL retains its row locks while
    /// other connections journal progress. SQLite releases its writer
    /// reservation but retains location pins. Take a fresh SQL snapshot for
    /// the caller's final authorization and publication checks.
    pub(crate) async fn during_io<T, E>(
        &mut self,
        io: impl Future<Output = Result<T, E>>,
    ) -> Result<T, E>
    where
        E: From<sqlx::Error>,
    {
        match self {
            Self::Postgres(_) => io.await,
            Self::Sqlite(tx) => {
                // Preflight has nothing to commit. Never publish metadata
                // by accident while releasing the writer for the I/O journal.
                tx.active
                    .take()
                    .ok_or(sqlx::Error::PoolClosed)?
                    .rollback()
                    .await?;
                let write = tx.writer.take().is_some();
                // A failed copy may still have a concurrent winning receipt.
                // Reopen before returning so the caller can check that receipt.
                let result = io.await;
                if write {
                    tx.writer = Some(tx.owner.writer.clone().lock_owned().await);
                    tx.active = Some(tx.owner.pool.begin_with("BEGIN IMMEDIATE").await?);
                } else {
                    tx.active = Some(tx.owner.pool.begin().await?);
                }
                result
            }
        }
    }

    pub(crate) async fn commit(self) -> sqlx::Result<()> {
        match self {
            Self::Postgres(tx) => tx.commit().await,
            Self::Sqlite(mut tx) => {
                tx.active
                    .take()
                    .ok_or(sqlx::Error::PoolClosed)?
                    .commit()
                    .await
            }
        }
    }

    pub(crate) async fn rollback(self) -> sqlx::Result<()> {
        match self {
            Self::Postgres(tx) => tx.rollback().await,
            Self::Sqlite(mut tx) => {
                tx.active
                    .take()
                    .ok_or(sqlx::Error::PoolClosed)?
                    .rollback()
                    .await
            }
        }
    }
}

impl LocalTransaction<'_> {
    pub(crate) fn connection(&mut self) -> sqlx::Result<&mut sqlx::SqliteConnection> {
        self.active.as_deref_mut().ok_or(sqlx::Error::PoolClosed)
    }
}

/// Run a reader on either the caller's transaction or its pool.
pub(crate) enum Read<'a, 't> {
    Pool(&'a Pool),
    Transaction(&'a mut Transaction<'t>),
}

impl<'a> From<&'a Pool> for Read<'a, 'a> {
    fn from(pool: &'a Pool) -> Self {
        Self::Pool(pool)
    }
}

impl<'a, 't> From<&'a mut Transaction<'t>> for Read<'a, 't> {
    fn from(tx: &'a mut Transaction<'t>) -> Self {
        Self::Transaction(tx)
    }
}

impl Read<'_, '_> {
    pub(crate) const fn engine(&self) -> Engine {
        match self {
            Self::Pool(pool) => pool.engine(),
            Self::Transaction(tx) => tx.engine(),
        }
    }
}
