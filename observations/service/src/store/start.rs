use std::{path::Path, time::Duration};

use prism3d_contracts::snapshots_v1::{History, Module, SnapshotError};
use prism3d_contracts::storage::objects_v1::ObjectRef;
use prism3d_snapshots::{Config, Database, Participant, Schema, View};
use sea_query::{Expr, ExprTrait, OnConflict, Query, SelectStatement};
use sqlx::postgres::PgPoolOptions;
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous};
use sqlx::{ConnectOptions, Connection, migrate::Migrator};
use uuid::Uuid;

use super::{INPUTS, Pool, RETENTION, SAMPLES, SERIES, SOURCES, STREAMS, Store};

const OWNER: &str = "observation_owner";
const TABLES: &[&str] = &[
    "_sqlx_migrations",
    OWNER,
    SOURCES,
    SERIES,
    SAMPLES,
    STREAMS,
    INPUTS,
    RETENTION,
];
static SQLITE: Migrator = sqlx::migrate!("./migrations/sqlite");
static POSTGRES: Migrator = sqlx::migrate!("./migrations/postgres");
// Match the other owner pools: a busy store is not an empty workshop.
const WAIT: Duration = Duration::from_secs(5);

/// An owner that fails admission must not be replaced by a fresh store.
#[derive(Debug, thiserror::Error)]
pub enum StartError {
    #[error("Observations requires an explicit PostgreSQL database")]
    PostgresUrl,
    #[error("cannot open or inspect the Observations database")]
    Database(#[from] sqlx::Error),
    #[error("Observations requires a dedicated database")]
    NotDedicated,
    #[error("cannot migrate the Observations database")]
    Migration(#[from] sqlx::migrate::MigrateError),
    #[error("the stored Observations history is missing or does not match deployment evidence")]
    DifferentHistory,
}

#[derive(PartialEq, Eq)]
enum Layout {
    Empty,
    Upgrade(i64),
    Current,
}

fn layout(names: Vec<(String,)>) -> Result<Layout, StartError> {
    if names.is_empty() {
        return Ok(Layout::Empty);
    }
    if names.iter().any(|(name,)| !TABLES.contains(&name.as_str())) {
        return Err(StartError::NotDedicated);
    }
    if names.len() == TABLES.len() {
        return Ok(Layout::Current);
    }
    // Prior layouts must lack exactly the tables added by subsequent migrations.
    let missing: Vec<_> = TABLES
        .iter()
        .copied()
        .filter(|table| !names.iter().any(|(name,)| name == table))
        .collect();
    match missing.as_slice() {
        [STREAMS, INPUTS, RETENTION] => Ok(Layout::Upgrade(1)),
        [RETENTION] => Ok(Layout::Upgrade(2)),
        _ => Err(StartError::DifferentHistory),
    }
}

pub(super) fn lineage() -> SelectStatement {
    Query::select()
        .columns(["installation", "timeline"])
        .from(OWNER)
        .take()
}

pub(super) fn identity(history: History) -> (Uuid, Uuid) {
    (history.installation.into(), history.timeline.into())
}

// No managed archive references exist in v1. An empty inventory still
// requires a successful export and a lineage check against that exact image.
async fn inventory(mut view: View<'_>, history: History) -> Result<Vec<ObjectRef>, SnapshotError> {
    if view.all::<(Uuid, Uuid)>(lineage()).await? != [identity(history)] {
        return Err(SnapshotError::Diverged);
    }
    Ok(Vec::new())
}

impl Pool {
    fn migrations(&self) -> &'static Migrator {
        match self {
            Self::Sqlite(_) => &SQLITE,
            Self::Postgres(_) => &POSTGRES,
        }
    }
}

impl Store {
    pub(crate) async fn sqlite(path: &Path, history: History) -> Result<Self, StartError> {
        let options = SqliteConnectOptions::new()
            .filename(path)
            .create_if_missing(true)
            .foreign_keys(true)
            .synchronous(SqliteSynchronous::Full)
            .busy_timeout(WAIT);
        // Reject a peer's file before switching its journal mode or migrating.
        let mut conn = options.connect().await?;
        let objects = Query::select()
            .expr(Expr::cust("case when type = 'table' then name else '' end"))
            .from("sqlite_schema")
            .and_where(Expr::col("type").is_in(["table", "view", "trigger"]))
            .and_where(Expr::col("name").is_not_in([
                "sqlite_sequence",
                "sqlite_stat1",
                "sqlite_stat4",
            ]))
            .take();
        let dialect = || sea_query::SqliteQueryBuilder;
        let existing = layout(fetch!(&mut conn, dialect, objects, fetch_all))?;
        drop(conn);
        let pool = SqlitePoolOptions::new()
            .acquire_timeout(WAIT)
            .connect_with(options.journal_mode(SqliteJournalMode::Wal))
            .await?;
        Self::admit(Pool::Sqlite(pool), history, existing).await
    }

    pub(crate) async fn postgres(url: &str, history: History) -> Result<Self, StartError> {
        if !url::Url::parse(url).is_ok_and(|url| {
            matches!(url.scheme(), "postgres" | "postgresql")
                && url.has_authority()
                && !url.path().trim_matches('/').is_empty()
                && !url.query_pairs().any(|(k, _)| k == "dbname")
        }) {
            return Err(StartError::PostgresUrl);
        }
        let pool = PgPoolOptions::new()
            .acquire_timeout(WAIT)
            .connect(url)
            .await?;
        let mut conn = pool.acquire().await?;
        let dialect = || sea_query::PostgresQueryBuilder;
        let schema = Query::select()
            .expr(Expr::cust("current_schema()::text"))
            .take();
        let (name,): (String,) = fetch!(conn, dialect, schema, fetch_one);
        if name != "public" {
            return Err(StartError::NotDedicated);
        }
        let objects = Query::select()
            .expr(Expr::cust("case when relkind = 'r' and relnamespace = 'public'::regnamespace then relname::text else '' end"))
            .from(("pg_catalog", "pg_class"))
            .and_where(Expr::cust("relnamespace <> 'information_schema'::regnamespace and not starts_with(relnamespace::regnamespace::text, 'pg_')"))
            .and_where(Expr::cust("relkind in ('r','p','f','m','v','S')"))
            .take();
        let existing = layout(fetch!(conn, dialect, objects, fetch_all))?;
        drop(conn);
        Self::admit(Pool::Postgres(pool), history, existing).await
    }

    async fn admit(pool: Pool, history: History, existing: Layout) -> Result<Self, StartError> {
        let (installation, timeline) = identity(history);
        let migrations = pool.migrations();
        with_backend!(&pool, |pool, builder| {
            let mut conn = pool.acquire().await?;
            // SQLx takes a session lock on Postgres. Close the connection
            // even if migration or admission is cancelled.
            conn.close_on_drop();
            // SQLx's per-migration transactions are savepoints here. A first
            // start must commit both the schema and the verified owner or neither.
            let mut tx = conn.begin().await?;
            // Losing a table must not look like a pending schema upgrade.
            if let Layout::Upgrade(expected) = existing {
                let version = Query::select()
                    .expr(Expr::col("version").max())
                    .from("_sqlx_migrations")
                    .take();
                let (last,): (Option<i64>,) = fetch!(tx, builder, version, fetch_one);
                if last != Some(expected) {
                    return Err(StartError::DifferentHistory);
                }
            }
            migrations.run(&mut *tx).await?;
            if existing == Layout::Empty {
                let add = Query::insert()
                    .into_table(OWNER)
                    .columns(["singleton", "installation", "timeline"])
                    .values_panic([1.into(), installation.into(), timeline.into()])
                    .on_conflict(OnConflict::column("singleton").do_nothing().to_owned())
                    .take();
                execute!(tx, builder, add);
            }
            let saved: Option<(Uuid, Uuid)> = fetch!(tx, builder, lineage(), fetch_optional);
            if saved != Some((installation, timeline)) {
                return Err(StartError::DifferentHistory);
            }
            tx.commit().await?;
        });
        Ok(Self { pool, history })
    }

    pub(crate) fn snapshot(&self, config: Config) -> Participant {
        let history = self.history;
        let db = match &self.pool {
            Pool::Sqlite(pool) => Database::sqlite(pool, &SQLITE),
            Pool::Postgres(pool) => Database::postgres(pool, &POSTGRES),
        };
        db.participant_in_history(
            config,
            Schema {
                module: Module::Observations,
                tables: TABLES,
                sequences: &[],
                inventory: Some(Box::new(move |view| Box::pin(inventory(view, history)))),
            },
            history,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn history() -> History {
        History {
            installation: Uuid::from_u128(1).into(),
            timeline: Uuid::from_u128(2).into(),
        }
    }

    async fn interrupt(pool: Pool) {
        // Withhold the first owner insert to force refusal after the migration
        // has run, at the point where an interruption used to strand the schema.
        assert!(matches!(
            Store::admit(pool, history(), Layout::Current).await,
            Err(StartError::DifferentHistory)
        ));
    }

    #[tokio::test]
    async fn sqlite_restarts_after_failed_first_admission() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("owner.db");
        let options = SqliteConnectOptions::new()
            .filename(&path)
            .create_if_missing(true);
        interrupt(Pool::Sqlite(
            SqlitePoolOptions::new()
                .connect_with(options)
                .await
                .unwrap(),
        ))
        .await;
        Store::sqlite(&path, history()).await.unwrap();
    }

    #[tokio::test]
    async fn postgres_restarts_after_failed_first_admission() {
        let db = test_support::postgres().await;
        interrupt(Pool::Postgres(db.pool.clone())).await;
        Store::postgres(&db.url, history()).await.unwrap();
    }
}
