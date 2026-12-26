//! Projects owns one database. Stores build once and execute with the selected SQLx driver.

pub(crate) mod expressions;
mod migrations;
pub(crate) mod query;
mod reservations;
mod transaction;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use prism3d_contracts::snapshots_v1::{ExternalRequirement, Module};
use prism3d_snapshots::{Config, Participant, Schema};
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions, SqliteSynchronous};
use sqlx::{PgPool, SqlitePool};
use tokio::sync::Mutex;
use uuid::Uuid;

use crate::{PROJECTS_OWNER, StartError, accounting};
pub(crate) use query::{query_pool, query_read, query_tx};
pub(crate) use transaction::{Read, Transaction};

/// Selects the Projects database, independently of Host and managed Storage.
pub enum Database {
    Postgres(String),
    Sqlite(PathBuf),
}

impl Database {
    /// Validate the explicit opt-in before starting the independent Storage catalog.
    pub fn postgres(url: String) -> Result<Self, StartError> {
        validate_postgres_url(&url)?;
        Ok(Self::Postgres(url))
    }
}

fn validate_postgres_url(url: &str) -> Result<(), StartError> {
    // Do not let an empty value resolve through SQLx's PG* defaults.
    if !url.starts_with("postgres://") && !url.starts_with("postgresql://") {
        return Err(StartError::Connect(sqlx::Error::Configuration(
            "DATABASE_URL must be a PostgreSQL connection URL".into(),
        )));
    }
    Ok(())
}

/// The actual engine of the Projects owner database.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Engine {
    Postgres,
    Sqlite,
}

/// Typed connections for the Projects owner database.
#[derive(Clone, Debug)]
pub enum Pool {
    Postgres(PgPool),
    Sqlite(SqliteOwner),
}

/// The local pool and the reservation for Projects' write operations.
#[derive(Clone, Debug)]
pub struct SqliteOwner {
    pub(crate) pool: SqlitePool,
    writer: Arc<Mutex<()>>,
    reservations: Arc<reservations::Reservations>,
}

impl From<PgPool> for Pool {
    fn from(pool: PgPool) -> Self {
        Self::Postgres(pool)
    }
}

impl From<SqlitePool> for Pool {
    fn from(pool: SqlitePool) -> Self {
        Self::Sqlite(SqliteOwner {
            pool,
            writer: Arc::default(),
            reservations: Arc::default(),
        })
    }
}

impl Pool {
    /// Open and migrate the selected database. A PostgreSQL failure never
    /// creates or opens a local file instead.
    pub async fn connect(database: &Database) -> Result<Self, StartError> {
        match database {
            Database::Postgres(url) => {
                validate_postgres_url(url)?;
                let pool = PgPool::connect(url).await.map_err(StartError::Connect)?;
                migrations::postgres(&pool).await?;
                Ok(pool.into())
            }
            Database::Sqlite(path) => {
                let pool = open_sqlite(path).await.map_err(StartError::Connect)?;
                migrations::sqlite(&pool).await?;
                Ok(pool.into())
            }
        }
    }

    /// Report which driver this pool actually uses.
    pub const fn engine(&self) -> Engine {
        match self {
            Self::Postgres(_) => Engine::Postgres,
            Self::Sqlite(_) => Engine::Sqlite,
        }
    }

    /// Borrow the SQLx PostgreSQL pool when that engine is selected.
    pub const fn postgres(&self) -> Option<&PgPool> {
        match self {
            Self::Postgres(pool) => Some(pool),
            Self::Sqlite(_) => None,
        }
    }

    /// Borrow the SQLx SQLite pool when that engine is selected.
    pub const fn sqlite(&self) -> Option<&SqlitePool> {
        match self {
            Self::Postgres(_) => None,
            Self::Sqlite(owner) => Some(&owner.pool),
        }
    }

    /// Register Projects under its Storage namespace for installation snapshots.
    /// Supply the independently verified Storage lineage for a managed Library,
    /// and external data identities for editable directories or legacy storage.
    #[must_use]
    pub fn snapshot(&self, mut config: Config, lineage: Option<Uuid>) -> Participant {
        config.namespace = PROJECTS_OWNER.into();
        let has_external = config
            .requirements
            .iter()
            .any(|item| matches!(item, ExternalRequirement::Data(_)));
        let (db, tables, sequences) = match self {
            Self::Postgres(pool) => (
                prism3d_snapshots::Database::postgres(pool, &migrations::POSTGRES),
                migrations::POSTGRES_TABLES,
                migrations::POSTGRES_SEQUENCES,
            ),
            Self::Sqlite(owner) => (
                prism3d_snapshots::Database::sqlite(&owner.pool, &migrations::SQLITE),
                migrations::SQLITE_TABLES,
                &[][..],
            ),
        };
        db.participant(
            config,
            Schema {
                module: Module::Projects,
                tables,
                sequences,
                inventory: Some(Box::new(move |view| {
                    Box::pin(accounting::snapshot(view, lineage, has_external))
                })),
            },
        )
    }
}

async fn open_sqlite(path: &Path) -> sqlx::Result<SqlitePool> {
    #[cfg(unix)]
    {
        // This owner can hold integration credentials. Don't use the umask
        // or change permissions of a file that already exists.
        match tokio::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(path)
            .await
        {
            Ok(_) => (),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => (),
            Err(error) => return Err(sqlx::Error::Io(error)),
        }
    }
    let options = SqliteConnectOptions::new()
        .filename(path)
        .create_if_missing(true)
        .foreign_keys(true)
        .synchronous(SqliteSynchronous::Full)
        .busy_timeout(Duration::from_secs(5))
        .collation("projects_fold", |a, b| {
            a.chars()
                .flat_map(char::to_lowercase)
                .cmp(b.chars().flat_map(char::to_lowercase))
        });
    SqlitePoolOptions::new().connect_with(options).await
}
