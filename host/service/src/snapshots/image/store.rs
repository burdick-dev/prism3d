//! Host-only consistent images. The deployment cut also excludes migrations.
use std::path::Path;

use futures_util::TryStreamExt;
use prism3d_contracts::snapshots_v1::{DatabaseFormat, SchemaVersion, SnapshotError};
use rusqlite::{Connection, OpenFlags, backup};
use sea_query::{Expr, ExprTrait, PostgresQueryBuilder, Query};
use sea_query_sqlx::SqlxBinder;

use crate::{HostPool, POSTGRES_MIGRATOR, SQLITE_MIGRATOR};

// Bound private scratch and admitted readers. This adapter is for Host
// settings and identity, never for an arbitrary owner's history or media.
pub(super) const MAX_BYTES: usize = 64 * 1024 * 1024;

#[derive(Debug, thiserror::Error)]
pub(super) enum Error {
    #[error("Host database unavailable")]
    Database(#[from] sqlx::Error),
    #[error("SQLite online backup failed")]
    Backup(#[from] rusqlite::Error),
    #[error("Host image worker stopped")]
    Worker(#[from] tokio::task::JoinError),
    #[error("Host image I/O failed")]
    File(#[from] std::io::Error),
    #[error("unsupported Host image or schema")]
    Unsupported,
}

impl Error {
    pub fn export(self) -> SnapshotError {
        tracing::warn!(error = %self, "Host image export failed");
        SnapshotError::ExportFailed
    }
}

pub(super) async fn export(
    pool: &HostPool,
) -> Result<(DatabaseFormat, SchemaVersion, Vec<u8>), Error> {
    if !crate::store::valid_history(pool).await? {
        return Err(Error::Unsupported);
    }
    let (format, migrations, bytes) = match pool {
        HostPool::Sqlite(db) => {
            let path = db.connect_options().get_filename().to_owned();
            let data = tokio::task::spawn_blocking(move || sqlite(&path, MAX_BYTES)).await??;
            (DatabaseFormat::SqliteOnlineBackup, &SQLITE_MIGRATOR, data)
        }
        HostPool::Postgres(db) => (
            DatabaseFormat::PostgresExport,
            &POSTGRES_MIGRATOR,
            postgres(db, MAX_BYTES).await?,
        ),
    };
    let version = migrations
        .iter()
        .last()
        .and_then(|m| u64::try_from(m.version).ok())
        .ok_or(Error::Unsupported)?;
    Ok((format, SchemaVersion(version), bytes))
}

fn sqlite(path: &Path, limit: usize) -> Result<Vec<u8>, Error> {
    let mut source = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let view = source.transaction()?;
    let pages: u32 = view.pragma_query_value(None, "page_count", |row| row.get(0))?;
    let size: u32 = view.pragma_query_value(None, "page_size", |row| row.get(0))?;
    if pages == 0 || u64::from(pages) * u64::from(size) > limit as u64 {
        return Err(Error::Unsupported);
    }
    let mut image = Connection::open_in_memory()?;
    if !matches!(
        backup::Backup::new(&view, &mut image)?.step(-1)?,
        backup::StepResult::Done
    ) {
        return Err(Error::Unsupported);
    }
    Ok(image.serialize("main")?.to_vec())
}

// This logical format is replayed against the exact paired migration history.
// Static identifiers prevent exporting a table placed here by another owner.
const TABLES: &[&str] = &[
    "_sqlx_migrations",
    "login_attempts",
    "sign_in_policy",
    "profiles",
    "profile_sign_ins",
    "passkeys",
    "workshop_admin_bootstrap",
    "join_codes",
    "ai_providers",
    "ai_settings_key_check",
    "ai_model_choices",
    "ai_chatgpt_sign_ins",
    "ai_chatgpt_host",
    "home_assistant_connection",
    "release_updates",
    "installation_snapshots",
];

async fn postgres(pool: &sqlx::PgPool, limit: usize) -> Result<Vec<u8>, Error> {
    let mut tx = pool
        .begin_with("BEGIN ISOLATION LEVEL REPEATABLE READ READ ONLY")
        .await?;
    // A later migration adding a table must update the exporter too. Fail
    // closed instead of omitting rows or discovering arbitrary tables to read.
    let (sql, args) = Query::select()
        .expr(Expr::cust("tablename::text"))
        .from(("pg_catalog", "pg_tables"))
        .and_where(Expr::col("schemaname").eq("public"))
        .build_sqlx(PostgresQueryBuilder);
    let tables: Vec<String> = sqlx::query_scalar_with(sqlx::AssertSqlSafe(sql), args)
        .fetch_all(&mut *tx)
        .await?;
    if tables.len() != TABLES.len() || tables.iter().any(|table| !TABLES.contains(&table.as_str()))
    {
        return Err(Error::Unsupported);
    }
    let mut output = Vec::new();
    for &table in TABLES {
        // JSON Lines: [table, row]. Preserve PostgreSQL's own JSON rendering
        // verbatim, including bytea, arrays and arbitrary-precision numerics.
        let (sql, args) = Query::select()
            .expr(Expr::cust_with_expr(
                "json_build_array($1::text, r)::text",
                Expr::val(table),
            ))
            .from_as(("public", table), "r")
            .build_sqlx(PostgresQueryBuilder);
        let mut rows =
            sqlx::query_scalar_with::<_, String, _>(sqlx::AssertSqlSafe(sql), args).fetch(&mut *tx);
        while let Some(row) = rows.try_next().await? {
            if row.len() >= limit - output.len() {
                return Err(Error::Unsupported);
            }
            output.extend_from_slice(row.as_bytes());
            output.push(b'\n');
        }
    }
    tx.commit().await?;
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;
    use test_support::HostDatabase;

    #[tokio::test]
    async fn a_bounded_export_fails_without_handing_off_a_partial_image() {
        let db = HostDatabase::start().await;
        let result = match &db.pool {
            HostPool::Sqlite(_) => sqlite(&db.sqlite_path().unwrap(), 1),
            HostPool::Postgres(pool) => postgres(pool, 1).await,
        };
        assert!(matches!(result, Err(Error::Unsupported)));
    }

    #[tokio::test]
    async fn a_new_table_cannot_silently_disappear_from_a_logical_export() {
        let db = HostDatabase::start_postgres().await;
        let pool = db.pool.postgres().unwrap();
        sqlx::query("create table new_host_data (id int)")
            .execute(pool)
            .await
            .unwrap();
        assert!(matches!(
            postgres(pool, MAX_BYTES).await,
            Err(Error::Unsupported)
        ));
    }
}
