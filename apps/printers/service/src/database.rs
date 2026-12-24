//! Machines' SQL boundary. Stores keep their statements and the transaction
//! that holds their preconditions; only rendering and execution are dispatched.

use std::{path::Path, time::Duration};

use chrono::{DateTime, Utc};
use sqlx::{
    Acquire, PgPool, SqlitePool,
    sqlite::{SqliteConnectOptions, SqlitePoolOptions, SqliteSynchronous},
};

pub mod expressions;
mod migrations;
#[doc(hidden)]
pub mod query;

pub use crate::{query_pool, query_read, query_tx};
pub use expressions::now;
pub use migrations::MigrationError;
pub(crate) use migrations::POSTGRES;
pub use query::{Row, RowsAffected, sqlite_args};

// Some session guards intentionally span a bounded command. A different
// SQLite writer fails closed if it cannot get its reservation in this time.
const WRITER_WAIT: Duration = Duration::from_secs(5);

/// The selected engine for Machines, independent of every other owner.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Engine {
    Postgres,
    Sqlite,
}

/// The Machines database, never a Host, Filament or Projects executor.
#[derive(Clone, Debug)]
pub enum Pool {
    Postgres(PgPool),
    Sqlite(SqlitePool),
}

impl From<PgPool> for Pool {
    fn from(pool: PgPool) -> Self {
        Self::Postgres(pool)
    }
}

impl Pool {
    /// Connect to exactly the configured engine, without falling back.
    pub async fn connect(postgres_url: Option<&str>, sqlite_path: &Path) -> sqlx::Result<Self> {
        match postgres_url {
            Some(url) => PgPool::connect(url).await.map(Self::Postgres),
            None => {
                #[cfg(unix)]
                create_private_file(sqlite_path).await?;
                let options = SqliteConnectOptions::new()
                    .filename(sqlite_path)
                    .create_if_missing(true)
                    .foreign_keys(true)
                    .pragma("recursive_triggers", "ON")
                    .synchronous(SqliteSynchronous::Full)
                    .busy_timeout(WRITER_WAIT)
                    .collation("machines_fold", |a, b| {
                        a.chars()
                            .flat_map(char::to_lowercase)
                            .cmp(b.chars().flat_map(char::to_lowercase))
                    });
                SqlitePoolOptions::new()
                    .connect_with(options)
                    .await
                    .map(Self::Sqlite)
            }
        }
    }

    pub const fn engine(&self) -> Engine {
        match self {
            Self::Postgres(_) => Engine::Postgres,
            Self::Sqlite(_) => Engine::Sqlite,
        }
    }

    pub const fn postgres(&self) -> Option<&PgPool> {
        match self {
            Self::Postgres(pool) => Some(pool),
            Self::Sqlite(_) => None,
        }
    }

    pub const fn sqlite(&self) -> Option<&SqlitePool> {
        match self {
            Self::Postgres(_) => None,
            Self::Sqlite(pool) => Some(pool),
        }
    }

    pub fn is_closed(&self) -> bool {
        match self {
            Self::Postgres(pool) => pool.is_closed(),
            Self::Sqlite(pool) => pool.is_closed(),
        }
    }

    pub async fn close(&self) {
        match self {
            Self::Postgres(pool) => pool.close().await,
            Self::Sqlite(pool) => pool.close().await,
        }
    }

    pub async fn close_event(&self) {
        match self {
            Self::Postgres(pool) => pool.close_event().await,
            Self::Sqlite(pool) => pool.close_event().await,
        }
    }

    /// Reserve the SQLite writer before reading a mutation or command's
    /// preconditions. PostgreSQL stores still take their specific locks.
    pub async fn begin(&self) -> sqlx::Result<Transaction<'static>> {
        match self {
            Self::Postgres(pool) => pool.begin().await.map(Transaction::Postgres),
            Self::Sqlite(pool) => begin_local(pool).await,
        }
    }

    /// Keep explicit READ COMMITTED where a PostgreSQL fence rechecks state
    /// after taking a lock.
    pub async fn begin_read_committed(&self) -> sqlx::Result<Transaction<'static>> {
        match self {
            Self::Postgres(pool) => pool
                .begin_with("begin isolation level read committed")
                .await
                .map(Transaction::Postgres),
            Self::Sqlite(pool) => begin_local(pool).await,
        }
    }

    /// Placement must not wait behind a conflicting mutation. Use a
    /// connection with a non-waiting SQLite busy handler rather than
    /// changing the normal writer timeout on a pooled connection.
    pub async fn begin_nowait(&self) -> sqlx::Result<Transaction<'static>> {
        match self {
            Self::Postgres(pool) => pool.begin().await.map(Transaction::Postgres),
            Self::Sqlite(pool) => {
                if pool.is_closed() {
                    return Err(sqlx::Error::PoolClosed);
                }
                let options = (*pool.connect_options())
                    .clone()
                    .busy_timeout(Duration::ZERO);
                let placement = SqlitePoolOptions::new()
                    .max_connections(1)
                    .connect_lazy_with(options);
                begin_local(&placement).await
            }
        }
    }

    /// Read related rows from one snapshot without SQLite's writer reservation.
    pub async fn read(&self) -> sqlx::Result<Transaction<'static>> {
        match self {
            Self::Postgres(pool) => pool
                .begin_with("begin isolation level repeatable read read only")
                .await
                .map(Transaction::Postgres),
            Self::Sqlite(pool) => Ok(Transaction::Sqlite(pool.begin().await?, Utc::now())),
        }
    }
}

async fn begin_local(pool: &SqlitePool) -> sqlx::Result<Transaction<'static>> {
    let tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    Ok(Transaction::Sqlite(tx, Utc::now()))
}

#[cfg(unix)]
async fn create_private_file(path: &Path) -> sqlx::Result<()> {
    // This file can store credentials. Do not rely on the caller's umask.
    match tokio::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
        .await
    {
        Ok(_) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => Ok(()),
        Err(error) => Err(sqlx::Error::Io(error)),
    }
}

/// A native transaction, held for the lifetime of a Machines mutation or fence.
pub enum Transaction<'a> {
    Postgres(sqlx::PgTransaction<'a>),
    Sqlite(sqlx::SqliteTransaction<'a>, DateTime<Utc>),
}

impl Transaction<'_> {
    pub const fn engine(&self) -> Engine {
        match self {
            Self::Postgres(_) => Engine::Postgres,
            Self::Sqlite(..) => Engine::Sqlite,
        }
    }

    /// Like `now()` on PostgreSQL, this instant is fixed for the transaction.
    pub fn now(&self) -> sea_query::Expr {
        match self {
            Self::Postgres(_) => now(Engine::Postgres),
            Self::Sqlite(_, time) => sea_query::Expr::val(*time),
        }
    }

    pub async fn savepoint(&mut self) -> sqlx::Result<Transaction<'_>> {
        match self {
            Self::Postgres(tx) => tx.begin().await.map(Transaction::Postgres),
            Self::Sqlite(tx, time) => Ok(Transaction::Sqlite(tx.begin().await?, *time)),
        }
    }

    pub async fn commit(self) -> sqlx::Result<()> {
        match self {
            Self::Postgres(tx) => tx.commit().await,
            Self::Sqlite(tx, _) => tx.commit().await,
        }
    }

    pub async fn rollback(self) -> sqlx::Result<()> {
        match self {
            Self::Postgres(tx) => tx.rollback().await,
            Self::Sqlite(tx, _) => tx.rollback().await,
        }
    }
}

/// Read from the pool or the caller's existing transaction, never both.
pub enum Read<'a, 't> {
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

impl<'t> Read<'_, 't> {
    pub const fn engine(&self) -> Engine {
        match self {
            Self::Pool(pool) => pool.engine(),
            Self::Transaction(tx) => tx.engine(),
        }
    }

    pub fn reborrow(&mut self) -> Read<'_, 't> {
        match self {
            Self::Pool(pool) => Read::Pool(pool),
            Self::Transaction(tx) => Read::Transaction(tx),
        }
    }
}
