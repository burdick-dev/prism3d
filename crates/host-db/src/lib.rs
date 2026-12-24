//! The Host owner has one database. Its identity and settings stores keep one
//! SeaQuery statement while SQLx retains the native pool and transaction types.

use std::{path::Path, time::Duration};

use chrono::{DateTime, Utc};
use sqlx::{
    PgPool, Postgres, Sqlite, SqlitePool,
    sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous},
};

#[doc(hidden)]
pub mod query;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Engine {
    Postgres,
    Sqlite,
}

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
    /// Select exactly one engine. An explicit PostgreSQL connection error is
    /// never permission to create or open a SQLite database.
    pub async fn connect(postgres_url: Option<&str>, sqlite_path: &Path) -> sqlx::Result<Self> {
        match postgres_url {
            Some(url) => PgPool::connect(url).await.map(Self::Postgres),
            None => {
                #[cfg(unix)]
                create_private_file(sqlite_path).await?;
                let options = sqlite_options(sqlite_path)
                    .create_if_missing(true)
                    .journal_mode(SqliteJournalMode::Wal);
                open_sqlite(options).await
            }
        }
    }

    /// Open for deployment-only commands. Do not create a file or change the
    /// journal mode of an existing file before verifying its owner history.
    pub async fn connect_existing(
        postgres_url: Option<&str>,
        sqlite_path: &Path,
    ) -> sqlx::Result<Self> {
        match postgres_url {
            Some(url) => PgPool::connect(url).await.map(Self::Postgres),
            None => open_sqlite(sqlite_options(sqlite_path)).await,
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

    /// SQLite has no row/table lock clauses. Reserve its writer slot before
    /// reading any condition that must remain valid through a mutation or an
    /// owner operation. PostgreSQL still takes the store's specific locks.
    pub async fn begin(&self) -> sqlx::Result<Transaction<'static>> {
        match self {
            Self::Postgres(pool) => pool.begin().await.map(Transaction::Postgres),
            Self::Sqlite(pool) => pool
                .begin_with("BEGIN IMMEDIATE")
                .await
                .map(|tx| Transaction::Sqlite(tx, Utc::now())),
        }
    }

    /// Read related evidence without reserving SQLite's writer slot. The
    /// snapshot is not an authorization fence for mutations or peer operations.
    pub async fn read_snapshot(&self) -> sqlx::Result<ReadSnapshot> {
        let tx = match self {
            Self::Postgres(pool) => Transaction::Postgres(pool.begin().await?),
            Self::Sqlite(pool) => Transaction::Sqlite(pool.begin().await?, Utc::now()),
        };
        Ok(ReadSnapshot(tx))
    }

    /// Keep the existing bounded read-committed PostgreSQL source fence.
    pub async fn begin_fence(&self) -> sqlx::Result<Transaction<'static>> {
        let mut tx = match self {
            Self::Postgres(pool) => Transaction::Postgres(
                pool.begin_with("begin isolation level read committed")
                    .await?,
            ),
            Self::Sqlite(_) => self.begin().await?,
        };
        tx.limit_source_wait().await?;
        Ok(tx)
    }
}

fn sqlite_options(path: &Path) -> SqliteConnectOptions {
    SqliteConnectOptions::new()
        .filename(path)
        .foreign_keys(true)
        .synchronous(SqliteSynchronous::Full)
        .busy_timeout(Duration::from_secs(5))
}

async fn open_sqlite(options: SqliteConnectOptions) -> sqlx::Result<Pool> {
    SqlitePoolOptions::new()
        .connect_with(options)
        .await
        .map(Pool::Sqlite)
}

#[cfg(unix)]
async fn create_private_file(path: &Path) -> sqlx::Result<()> {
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

#[derive(Debug)]
pub enum Transaction<'a> {
    Postgres(sqlx::Transaction<'a, Postgres>),
    Sqlite(sqlx::Transaction<'a, Sqlite>, DateTime<Utc>),
}

impl Transaction<'_> {
    pub const fn engine(&self) -> Engine {
        match self {
            Self::Postgres(_) => Engine::Postgres,
            Self::Sqlite(..) => Engine::Sqlite,
        }
    }

    /// Equivalent to PostgreSQL's transaction-start time, including when
    /// several statements use the same value as part of a logical write.
    pub fn now(&self) -> sea_query::Expr {
        match self {
            Self::Postgres(_) => sea_query::Expr::current_timestamp(),
            Self::Sqlite(_, time) => sea_query::Expr::val(*time),
        }
    }

    /// Bound a source check in the transaction already holding authorization.
    /// SQLite bounded its writer reservation in `begin`.
    pub async fn limit_source_wait(&mut self) -> sqlx::Result<()> {
        if let Self::Postgres(tx) = self {
            // ast-grep-ignore: owner-handwritten-query
            sqlx::query("set local statement_timeout = '5s'")
                .execute(&mut **tx)
                .await?;
        }
        Ok(())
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

/// A short transaction used only for reads, never to authorize a later write.
pub struct ReadSnapshot(Transaction<'static>);

impl ReadSnapshot {
    pub fn read(&mut self) -> Read<'_, 'static> {
        (&mut self.0).into()
    }

    pub async fn finish(self) -> sqlx::Result<()> {
        self.0.commit().await
    }
}

/// Some store queries read either the current owner or its caller's transaction.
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

pub fn now(engine: Engine) -> sea_query::Expr {
    match engine {
        Engine::Postgres => sea_query::Expr::current_timestamp(),
        Engine::Sqlite => sea_query::Expr::cust("strftime('%Y-%m-%dT%H:%M:%f','now') || '000Z'"),
    }
}

pub fn clock(engine: Engine) -> sea_query::Expr {
    match engine {
        Engine::Postgres => sea_query::Func::cust("clock_timestamp").into(),
        Engine::Sqlite => now(engine),
    }
}
