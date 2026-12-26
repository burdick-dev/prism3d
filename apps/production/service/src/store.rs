mod preparation;
mod queue;
mod snapshot;

use std::{path::Path, time::Duration};

use sqlx::postgres::PgPoolOptions;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions, SqliteSynchronous};
use sqlx::{PgPool, SqlitePool};
use url::Url;

pub use preparation::{PreparationError, RequestInputRecovery};
pub use queue::Entry;

const DATABASE_WAIT: Duration = Duration::from_secs(5);
static POSTGRES: sqlx::migrate::Migrator = sqlx::migrate!("./migrations/postgres");
static SQLITE: sqlx::migrate::Migrator = sqlx::migrate!("./migrations/sqlite");

/// The Production owner's database, never a peer's pool.
#[derive(Clone)]
pub struct Store(Pool);

#[derive(Clone)]
enum Pool {
    Postgres(PgPool),
    Sqlite(SqlitePool),
}

/// Failure to open the configured owner database.
#[derive(Debug, thiserror::Error)]
pub enum StartError {
    #[error("the Production PostgreSQL URL must name a database")]
    PostgresUrl,
    #[error("could not connect to the Production database")]
    Connect(#[source] sqlx::Error),
    #[error("could not check the Production database boundary")]
    Inspect(#[source] sqlx::Error),
    #[error("the configured Production database contains other owners' tables")]
    NotDedicated,
    #[error("the Production SQLite database did not enter WAL mode")]
    JournalMode,
    #[error("could not migrate the Production database")]
    Migrate(#[source] sqlx::migrate::MigrateError),
}

impl Store {
    /// Open and migrate the dedicated PostgreSQL owner.
    ///
    /// # Errors
    /// Refuses an invalid URL, an unreachable server or a peer schema.
    pub async fn connect(url: &str) -> Result<Self, StartError> {
        // SQLx accepts other URI schemes and can otherwise use a libpq default database.
        if !Url::parse(url).is_ok_and(|url| {
            matches!(url.scheme(), "postgres" | "postgresql")
                && url.has_authority()
                && url
                    .query_pairs()
                    .filter(|(key, _)| key == "dbname")
                    .last()
                    .map_or_else(
                        || !url.path().trim_start_matches('/').is_empty(),
                        |(_, database)| !database.is_empty(),
                    )
        }) {
            return Err(StartError::PostgresUrl);
        }
        let pool = PgPoolOptions::new()
            .acquire_timeout(DATABASE_WAIT)
            .connect(url)
            .await
            .map_err(StartError::Connect)?;
        let mut connection = pool.acquire().await.map_err(StartError::Connect)?;
        // SQLx's migration lock belongs to the session, even on failure.
        connection.close_on_drop();
        // ast-grep-ignore: owner-handwritten-query
        let dedicated: bool = sqlx::query_scalar(
            "select (current_schema() = 'public' and not exists (
                select from pg_catalog.pg_class c
                join pg_catalog.pg_namespace n on c.relnamespace=n.oid
                where n.nspname not in ('pg_catalog','information_schema')
                  and n.nspname not like 'pg!_%' escape '!'
                  and c.relkind in ('r','p','f','m','v')
                  and not (n.nspname='public' and c.relname in
                    ('_sqlx_migrations','submissions','plate_requests','reservations',
                     'request_input_preparations'))
            )) is true",
        )
        .fetch_one(&mut *connection)
        .await
        .map_err(StartError::Inspect)?;
        if !dedicated {
            return Err(StartError::NotDedicated);
        }
        POSTGRES
            .run(&mut *connection)
            .await
            .map_err(StartError::Migrate)?;
        Ok(Self(Pool::Postgres(pool)))
    }

    /// Open and migrate the dedicated local SQLite file.
    ///
    /// # Errors
    /// Refuses an inaccessible file or a peer schema.
    pub async fn connect_sqlite(path: &Path) -> Result<Self, StartError> {
        let options = SqliteConnectOptions::new()
            .filename(path)
            .create_if_missing(true)
            .foreign_keys(true)
            .synchronous(SqliteSynchronous::Full)
            .busy_timeout(DATABASE_WAIT);
        let pool = SqlitePoolOptions::new()
            .connect_with(options)
            .await
            .map_err(StartError::Connect)?;
        let mut connection = pool.acquire().await.map_err(StartError::Connect)?;
        // Inspect the file before changing its journal mode or migration history.
        // ast-grep-ignore: owner-handwritten-query
        let dedicated: bool = sqlx::query_scalar(
            "select not exists (
                select 1 from sqlite_schema
                where type in ('table', 'view', 'trigger')
                  and name not like 'sqlite\\_%' escape '\\'
                  and not (type = 'table' and name in
                    ('_sqlx_migrations','submissions','plate_requests','reservations',
                     'request_input_preparations'))
            )",
        )
        .fetch_one(&mut *connection)
        .await
        .map_err(StartError::Inspect)?;
        if !dedicated {
            return Err(StartError::NotDedicated);
        }
        // ast-grep-ignore: owner-handwritten-query
        let journal: String = sqlx::query_scalar("pragma journal_mode = wal")
            .fetch_one(&mut *connection)
            .await
            .map_err(StartError::Connect)?;
        if journal != "wal" {
            return Err(StartError::JournalMode);
        }
        SQLITE
            .run(&mut *connection)
            .await
            .map_err(StartError::Migrate)?;
        drop(connection);
        Ok(Self(Pool::Sqlite(pool)))
    }
}
