use std::path::Path;

use prism3d_contracts::snapshots_v1::SchemaVersion;
use prism3d_contracts::storage::objects_v1::ObjectRef;
use rusqlite::{Connection as Local, OpenFlags, backup};
use sea_query::{Expr, ExprTrait, Query, SqliteQueryBuilder};
use sqlx::{
    ConnectOptions, Connection as _, SqlitePool, migrate::Migrator, sqlite::SqliteJournalMode,
};

use super::{Connection, Error, Files, Schema, View, check_names};

pub(super) async fn export(
    pool: &SqlitePool,
    migrations: &Migrator,
    schema: &Schema,
    files: Files,
) -> Result<(SchemaVersion, Vec<ObjectRef>), Error> {
    let _live = pool.acquire().await?;
    let options = pool.connect_options();
    let source = options.get_filename().to_owned();
    let tables = schema.tables;
    let destination = files.scratch.clone();
    tokio::task::spawn_blocking(move || backup_database(&source, files, tables)).await??;

    // Reuse any owner-specific collations, but do not create WAL sidecars
    // or consult the live file when reading the selected references.
    let mut copy = options
        .as_ref()
        .clone()
        .filename(destination)
        .create_if_missing(false)
        .read_only(true)
        .immutable(true)
        .journal_mode(SqliteJournalMode::Memory)
        .connect()
        .await?;
    let report = View(Connection::Sqlite(&mut copy))
        .inventory(schema, migrations)
        .await?;
    copy.close().await?;
    Ok(report)
}

fn backup_database(source: &Path, files: Files, tables: &[&str]) -> Result<(), Error> {
    let mut source = Local::open_with_flags(source, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let view = source.transaction()?;
    let names = Query::select()
        .column("name")
        .from("sqlite_schema")
        .and_where(Expr::col("type").eq("table"))
        .and_where(Expr::col("name").is_not_in(["sqlite_sequence", "sqlite_stat1", "sqlite_stat4"]))
        .to_string(SqliteQueryBuilder);
    let names = view
        .prepare(&names)?
        .query_map([], |row| row.get(0))?
        .collect::<rusqlite::Result<Vec<String>>>()?;
    check_names(&names, tables)?;
    let pages: u32 = view.pragma_query_value(None, "page_count", |row| row.get(0))?;
    let size: u32 = view.pragma_query_value(None, "page_size", |row| row.get(0))?;
    if u64::from(pages) * u64::from(size) > files.limit {
        return Err(Error::Unsupported);
    }
    // SQLite needs a filename, not the descriptor used to create the partial.
    // Refuse a redirected staging path when SQLite reopens it for writing.
    let mut image = Local::open_with_flags(
        &files.scratch,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )?;
    // The partial file is disposable. A crash must not leave a named
    // rollback journal outside the two files covered by explicit release.
    image.pragma_update(None, "journal_mode", "memory")?;
    if !matches!(
        backup::Backup::new(&view, &mut image)?.step(-1)?,
        backup::StepResult::Done
    ) {
        return Err(Error::Unsupported);
    }
    Ok(())
}

#[cfg(all(test, unix))]
mod tests;
