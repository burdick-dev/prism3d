//! The owner reads its committed references from the same PostgreSQL
//! transaction or completed SQLite backup that supplies the copied rows.
mod postgres;
mod sqlite;

use prism3d_contracts::snapshots_v1::{DatabaseFormat, SchemaVersion, SnapshotError};
use prism3d_contracts::storage::objects_v1::ObjectRef;
use sea_query::{Order, PostgresQueryBuilder, Query, SelectStatement, SqliteQueryBuilder};
use sea_query_sqlx::SqlxBinder;
use sqlx::migrate::Migrator;
use sqlx::postgres::PgRow;
use sqlx::sqlite::SqliteRow;
use sqlx::{AssertSqlSafe, FromRow, PgConnection, PgPool, SqliteConnection, SqlitePool};

use crate::{Schema, files::Files};

enum Pool {
    Postgres(PgPool),
    Sqlite(SqlitePool),
}

/// One owner's configured engine and exact, embedded migration history.
pub struct Database {
    pool: Pool,
    migrations: &'static Migrator,
}

impl Database {
    #[must_use]
    pub fn sqlite(pool: &SqlitePool, migrations: &'static Migrator) -> Self {
        Self {
            pool: Pool::Sqlite(pool.clone()),
            migrations,
        }
    }

    #[must_use]
    pub fn postgres(pool: &PgPool, migrations: &'static Migrator) -> Self {
        Self {
            pool: Pool::Postgres(pool.clone()),
            migrations,
        }
    }

    pub(super) async fn export(
        &self,
        schema: &Schema,
        files: Files,
    ) -> Result<(DatabaseFormat, SchemaVersion, Vec<ObjectRef>), SnapshotError> {
        let scratch = files.start().await?;
        let (format, result) = match &self.pool {
            Pool::Postgres(pool) => (
                DatabaseFormat::PostgresExport,
                postgres::export(pool, self.migrations, schema, scratch, files.limit).await,
            ),
            Pool::Sqlite(pool) => (
                DatabaseFormat::SqliteOnlineBackup,
                sqlite::export(pool, self.migrations, schema, files).await,
            ),
        };
        let (version, objects) = result.map_err(Error::snapshot)?;
        Ok((format, version, objects))
    }
}

#[derive(Debug, thiserror::Error)]
enum Error {
    #[error("database read failed")]
    Database(#[from] sqlx::Error),
    #[error("online backup failed")]
    Backup(#[from] rusqlite::Error),
    #[error("backup worker stopped")]
    Worker(#[from] tokio::task::JoinError),
    #[error("image I/O failed")]
    File(#[from] std::io::Error),
    #[error("unsupported owner image or migration history")]
    Unsupported,
    #[error("cannot establish inventory")]
    Inventory(#[from] SnapshotError),
}

impl Error {
    fn snapshot(self) -> SnapshotError {
        if let Self::Inventory(error) = self {
            return error;
        }
        tracing::warn!(error = %self, "owner snapshot failed");
        SnapshotError::ExportFailed
    }
}

enum Connection<'a> {
    Postgres(&'a mut PgConnection),
    Sqlite(&'a mut SqliteConnection),
}

/// Read-only, confined to the owner's image. Cannot commit, change the
/// connection's settings or issue a second request against the live pool.
pub struct View<'a>(Connection<'a>);

impl View<'_> {
    /// Execute the participating owner's SeaQuery selection.
    ///
    /// # Errors
    /// A failed query or decoder invalidates the entire capture.
    pub async fn all<T>(&mut self, statement: SelectStatement) -> Result<Vec<T>, SnapshotError>
    where
        T: Send + Unpin + for<'r> FromRow<'r, PgRow> + for<'r> FromRow<'r, SqliteRow>,
    {
        let rows = match &mut self.0 {
            Connection::Postgres(conn) => {
                let (sql, args) = statement.build_sqlx(PostgresQueryBuilder);
                sqlx::query_as_with(AssertSqlSafe(sql), args)
                    .fetch_all(&mut **conn)
                    .await
            }
            Connection::Sqlite(conn) => {
                let (sql, args) = statement.build_sqlx(SqliteQueryBuilder);
                sqlx::query_as_with(AssertSqlSafe(sql), args)
                    .fetch_all(&mut **conn)
                    .await
            }
        };
        rows.map_err(|error| Error::Database(error).snapshot())
    }

    async fn inventory(
        mut self,
        schema: &Schema,
        migrations: &Migrator,
    ) -> Result<(SchemaVersion, Vec<ObjectRef>), Error> {
        let namespace = match self.0 {
            Connection::Postgres(_) => "public",
            Connection::Sqlite(_) => "main",
        };
        let query = Query::select()
            .columns(["version", "checksum", "success"])
            .from((namespace, "_sqlx_migrations"))
            .order_by("version", Order::Asc)
            .take();
        let history: Vec<(i64, Vec<u8>, bool)> = self.all(query).await?;
        if history.len() != migrations.iter().count()
            || !migrations
                .iter()
                .zip(&history)
                .all(|(migration, (version, checksum, success))| {
                    *success
                        && migration.version == *version
                        && migration.checksum.as_ref() == checksum
                })
        {
            return Err(Error::Unsupported);
        }
        let version = history
            .last()
            .and_then(|row| u64::try_from(row.0).ok())
            .ok_or(Error::Unsupported)?;
        let objects = match &schema.inventory {
            Some(read) => read(self).await?,
            None => Vec::new(),
        };
        Ok((SchemaVersion(version), objects))
    }
}

fn check_names(names: &[String], expected: &[&str]) -> Result<(), Error> {
    if names.len() != expected.len() || names.iter().any(|name| !expected.contains(&name.as_str()))
    {
        return Err(Error::Unsupported);
    }
    Ok(())
}
