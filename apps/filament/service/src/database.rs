//! Filament alone selects its SQL engine. Keep SQLx's typed pools and transactions.

use std::{path::Path, time::Duration};

use chrono::{DateTime, Utc};
use sqlx::{
    PgPool, Postgres, Sqlite, SqlitePool,
    sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous},
};

mod codecs;
pub(crate) mod expressions;
pub(crate) mod query;

pub(crate) use codecs::Stored;
pub(crate) use query::{Row, RowsAffected, query_pool, query_read, query_tx, sqlite_args};

pub(crate) fn now(engine: Engine) -> sea_query::Expr {
    match engine {
        Engine::Postgres => sea_query::Expr::current_timestamp(),
        Engine::Sqlite => sea_query::Expr::cust("strftime('%Y-%m-%dT%H:%M:%f','now') || '000Z'"),
    }
}

pub(crate) fn clock(engine: Engine) -> sea_query::Expr {
    match engine {
        Engine::Postgres => sea_query::Func::cust("clock_timestamp").into(),
        Engine::Sqlite => now(engine),
    }
}

pub(crate) fn place_code(engine: Engine) -> sea_query::Expr {
    match engine {
        Engine::Postgres => sea_query::Func::cust("place_code").into(),
        Engine::Sqlite => sea_query::Expr::cust("(SELECT code FROM available_place_code)"),
    }
}

pub(crate) fn spool_code(engine: Engine) -> sea_query::Expr {
    match engine {
        Engine::Postgres => sea_query::Func::cust("spool_code").into(),
        Engine::Sqlite => sea_query::Expr::cust("(SELECT code FROM available_spool_code)"),
    }
}

/// The actual engine selected for the Filament owner, not for the catalog or Host.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Engine {
    Postgres,
    Sqlite,
}

/// A connection pool for the Filament owner only.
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
    /// Connect only to the selected engine. A configured but invalid PostgreSQL URL fails.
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
                    .journal_mode(SqliteJournalMode::Wal)
                    .synchronous(SqliteSynchronous::Full)
                    .busy_timeout(Duration::from_secs(5));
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

    pub(crate) async fn closed(&self) {
        match self {
            Self::Postgres(pool) => pool.close_event().await,
            Self::Sqlite(pool) => pool.close_event().await,
        }
    }

    pub async fn migrate(&self) -> Result<(), sqlx::migrate::MigrateError> {
        match self {
            Self::Postgres(pool) => crate::migrate(pool).await,
            Self::Sqlite(pool) => crate::migrations::migrate_sqlite(pool).await,
        }
    }

    /// Take SQLite's writer reservation before reading preconditions. PostgreSQL
    /// keeps the existing per-row and advisory locks at the individual operations.
    pub async fn begin(&self) -> sqlx::Result<Transaction<'static>> {
        match self {
            Self::Postgres(pool) => pool.begin().await.map(Transaction::Postgres),
            Self::Sqlite(pool) => pool
                .begin_with("BEGIN IMMEDIATE")
                .await
                .map(Transaction::local),
        }
    }

    /// Start a read-only snapshot without reserving SQLite's writer slot.
    pub async fn read(&self) -> sqlx::Result<Transaction<'static>> {
        match self {
            Self::Postgres(pool) => {
                let mut tx = pool.begin().await?;
                // ast-grep-ignore: owner-handwritten-query
                sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY")
                    .execute(&mut *tx)
                    .await?;
                Ok(Transaction::Postgres(tx))
            }
            Self::Sqlite(pool) => pool.begin().await.map(Transaction::local),
        }
    }
}

#[cfg(unix)]
async fn create_private_file(path: &Path) -> sqlx::Result<()> {
    // SQLite otherwise creates the file with the process umask and its own
    // default mode. This owner can hold saved integration credentials.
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

pub enum Transaction<'a> {
    Postgres(sqlx::Transaction<'a, Postgres>),
    Sqlite(sqlx::Transaction<'a, Sqlite>, DateTime<Utc>),
}

/// Some read expressions also run on the caller's existing snapshot or write transaction.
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
    pub(crate) fn engine(&self) -> Engine {
        match self {
            Self::Pool(pool) => pool.engine(),
            Self::Transaction(tx) => tx.engine(),
        }
    }
}

impl<'a> Transaction<'a> {
    fn local(tx: sqlx::Transaction<'a, Sqlite>) -> Self {
        Self::Sqlite(tx, Utc::now())
    }

    pub const fn engine(&self) -> Engine {
        match self {
            Self::Postgres(_) => Engine::Postgres,
            Self::Sqlite(..) => Engine::Sqlite,
        }
    }

    /// Like PostgreSQL's `now()`, keep the logical change's time fixed for
    /// every statement in the transaction. `clock()` is the actual wall time.
    pub(crate) fn now(&self) -> sea_query::Expr {
        match self {
            Self::Postgres(_) => sea_query::Expr::current_timestamp(),
            Self::Sqlite(_, began_at) => sea_query::Expr::val(*began_at),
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
