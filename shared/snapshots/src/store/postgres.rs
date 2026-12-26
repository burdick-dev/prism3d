use futures_util::TryStreamExt;
use prism3d_contracts::snapshots_v1::SchemaVersion;
use prism3d_contracts::storage::objects_v1::ObjectRef;
use sea_query::{Expr, PostgresQueryBuilder, Query};
use sea_query_sqlx::SqlxBinder;
use sqlx::{AssertSqlSafe, PgPool, migrate::Migrator};
use tokio::io::{AsyncWriteExt, BufWriter};

use super::{Connection, Error, Files, Schema, View, check_names};

async fn check_schema(view: &mut View<'_>, schema: &Schema) -> Result<(), Error> {
    // A pooled connection can retain temporary names or a caller's search
    // path. Resolve owner inventory against public, and reject a row filter
    // rather than exporting just the subset visible to the database role.
    let settings = Query::select()
        .expr(Expr::cust(
            "pg_catalog.set_config('search_path', 'pg_catalog, public, pg_temp', true)",
        ))
        .expr(Expr::cust(
            "pg_catalog.set_config('row_security', 'off', true)",
        ))
        .take();
    view.all::<(String, String)>(settings).await?;
    // Reject drift before selecting any owner data. Never export tables
    // discovered at runtime or silently omit a later migration's relations.
    let query = Query::select()
        .expr(Expr::cust("relname::text"))
        .expr(Expr::cust("relkind::text"))
        .expr(Expr::cust("relnamespace = 'public'::regnamespace"))
        .from(("pg_catalog", "pg_class"))
        .and_where(Expr::cust("relnamespace <> 'information_schema'::regnamespace and not starts_with(relnamespace::regnamespace::text, 'pg_')"))
        .and_where(Expr::cust("relkind in ('r', 'p', 'f', 'm', 'S')"))
        .take();
    let names: Vec<(String, String, bool)> = view.all(query).await?;
    let mut tables = Vec::new();
    let mut sequences = Vec::new();
    for (name, kind, public) in names {
        match (kind.as_str(), public) {
            ("r", true) => tables.push(name),
            ("S", true) => sequences.push(name),
            _ => return Err(Error::Unsupported),
        }
    }
    check_names(&tables, schema.tables)?;
    check_names(&sequences, schema.sequences)
}

pub(super) async fn export(
    pool: &PgPool,
    migrations: &Migrator,
    schema: &Schema,
    files: Files,
) -> Result<(SchemaVersion, Vec<ObjectRef>), Error> {
    let mut tx = pool
        .begin_with("BEGIN ISOLATION LEVEL REPEATABLE READ READ ONLY")
        .await?;
    let mut view = View(Connection::Postgres(&mut tx));
    check_schema(&mut view, schema).await?;
    let report = view.inventory(schema, migrations).await?;
    let mut output = BufWriter::new(
        tokio::fs::OpenOptions::new()
            .write(true)
            .open(&files.scratch)
            .await?,
    );
    let mut remaining = files.limit;
    for &table in schema.tables.iter().chain(schema.sequences) {
        // Sequences aren't MVCC: the release's writer fence must include
        // nextval/setval through this export, including unused allocations.
        let record = if schema.sequences.contains(&table) {
            "json_build_array($1::text, json_build_object('last_value', r.last_value, 'is_called', r.is_called))::text"
        } else {
            "json_build_array($1::text, r)::text"
        };
        let (sql, args) = Query::select()
            .expr(Expr::cust_with_expr(record, Expr::val(table)))
            .from_as(("public", table), "r")
            .build_sqlx(PostgresQueryBuilder);
        let mut rows =
            sqlx::query_scalar_with::<_, String, _>(AssertSqlSafe(sql), args).fetch(&mut *tx);
        while let Some(row) = rows.try_next().await? {
            remaining = remaining
                .checked_sub(row.len() as u64 + 1)
                .ok_or(Error::Unsupported)?;
            output.write_all(row.as_bytes()).await?;
            output.write_all(b"\n").await?;
        }
    }
    output.flush().await?;
    tx.commit().await?;
    Ok(report)
}
