//! SQLx keeps native codecs on both engines. Only the pool and SQL dialect vary.

use prism3d_contracts::observations::measurements_v1::{Capability, Series};
use prism3d_contracts::snapshots_v1::History;
use sea_query::{Expr, ExprTrait, Query, SelectStatement};
use uuid::Uuid;

#[derive(Clone)]
pub(super) struct Store {
    pool: Pool,
    history: History,
}

#[derive(Clone)]
enum Backend<S, P> {
    Sqlite(S),
    Postgres(P),
}

type Pool = Backend<sqlx::SqlitePool, sqlx::PgPool>;
type Transaction =
    Backend<sqlx::Transaction<'static, sqlx::Sqlite>, sqlx::Transaction<'static, sqlx::Postgres>>;

macro_rules! with_backend {
    ($backend:expr, |$handle:pat_param, $builder:ident| $body:block) => {
        match $backend {
            crate::store::Backend::Sqlite($handle) => {
                let $builder = || sea_query::SqliteQueryBuilder;
                $body
            }
            crate::store::Backend::Postgres($handle) => {
                let $builder = || sea_query::PostgresQueryBuilder;
                $body
            }
        }
    };
}

// All identifiers are static. The binder sends every input as a parameter.
macro_rules! execute {
    ($conn:expr, $builder:expr, $stmt:expr) => {{
        use sea_query_sqlx::SqlxBinder;
        let (sql, args) = $stmt.build_sqlx($builder());
        sqlx::query_with(sqlx::AssertSqlSafe(sql), args)
            .execute(&mut *$conn)
            .await?
            .rows_affected()
    }};
}

macro_rules! fetch {
    ($conn:expr, $builder:expr, $stmt:expr, $method:ident) => {{
        use sea_query_sqlx::SqlxBinder;
        let (sql, args) = $stmt.build_sqlx($builder());
        sqlx::query_as_with(sqlx::AssertSqlSafe(sql), args)
            .$method(&mut *$conn)
            .await?
    }};
}

#[derive(Clone, Copy)]
enum Mode {
    Read,
    Write,
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum Failure {
    #[error("Observations history is absent or has changed")]
    Diverged,
    #[error(transparent)]
    Database(#[from] sqlx::Error),
}

impl Store {
    // Check lineage in the same snapshot as the result. For mutations the
    // owner row must also stay fixed until commit, even on cancellation.
    async fn begin(&self, mode: Mode) -> Result<Transaction, Failure> {
        let mut lineage = start::lineage();
        let mut tx = match (&self.pool, mode) {
            (Pool::Sqlite(pool), Mode::Read) => Transaction::Sqlite(pool.begin().await?),
            (Pool::Postgres(pool), Mode::Read) => Transaction::Postgres(
                pool.begin_with("BEGIN ISOLATION LEVEL REPEATABLE READ READ ONLY")
                    .await?,
            ),
            (Pool::Sqlite(pool), Mode::Write) => {
                Transaction::Sqlite(pool.begin_with("BEGIN IMMEDIATE").await?)
            }
            (Pool::Postgres(pool), Mode::Write) => {
                lineage.lock_shared();
                let mut tx = pool.begin().await?;
                // Match SQLite's busy timeout. A dispatched publication can
                // retain a Filament guard even after its caller disconnects.
                // Bound server-side waits without dropping a COMMIT future.
                let timeout = Query::select()
                    .expr(Expr::cust(
                        "pg_catalog.set_config('statement_timeout', '5s', true)",
                    ))
                    .take();
                let _: (String,) =
                    fetch!(tx, || sea_query::PostgresQueryBuilder, timeout, fetch_one);
                Transaction::Postgres(tx)
            }
        };
        let saved: Option<(Uuid, Uuid)> = with_backend!(&mut tx, |conn, builder| {
            fetch!(*conn, builder, lineage, fetch_optional)
        });
        if saved != Some(start::identity(self.history)) {
            return Err(Failure::Diverged);
        }
        Ok(tx)
    }
}

mod dryer;
mod read;
mod record;
mod retention;
mod start;
mod write;

pub use start::StartError;

const SERIES: &str = "observation_series";
const SOURCES: &str = "observation_sources";
const SAMPLES: &str = "observations";
const STREAMS: &str = "dryer_streams";
const INPUTS: &str = "dryer_inputs";
const RETENTION: &str = "graph_retention";

fn capability(kind: Capability) -> &'static str {
    match kind {
        Capability::Temperature => "temperature",
        Capability::RelativeHumidity => "humidity",
        Capability::FanSpeed => "fan",
        Capability::Power => "power",
        Capability::Energy => "energy",
    }
}

fn series_row(series: Series) -> SelectStatement {
    Query::select()
        .from(SERIES)
        .and_where(Expr::col("source").eq(Uuid::from(series.source)))
        .and_where(Expr::col("generation").eq(Uuid::from(series.generation)))
        .and_where(Expr::col("device").eq(Uuid::from(series.device)))
        .and_where(Expr::col("capability").eq(capability(series.capability)))
        .and_where(Expr::col("channel").eq(Uuid::from(series.channel)))
        .take()
}

#[derive(sqlx::FromRow)]
struct Journal {
    tail: i64,
    floor: i64,
    retained: i64,
    last: i64,
}

impl Journal {
    // Positions are positive and unique within a series. Count and maximum
    // together prove that no receipt in the expected prefix is missing.
    fn complete_through(&self, expected: i64) -> bool {
        self.retained == expected && self.last == expected
    }
}

fn totals(series: Series) -> SelectStatement {
    journal_totals(series_row(series), SAMPLES, "series_id")
}

fn journal_totals(
    mut stream: SelectStatement,
    table: &'static str,
    key: &'static str,
) -> SelectStatement {
    let counts = stream.columns(["id", "tail", "replay_floor"]).take();
    Query::select()
        .expr_as(Expr::col("tail").max().if_null(0_i64), "tail")
        .expr_as(Expr::col("replay_floor").max().if_null(0_i64), "floor")
        .expr_as(Expr::col("position").count(), "retained")
        .expr_as(Expr::col("position").max().if_null(0_i64), "last")
        .from_subquery(counts, "s")
        .left_join(table, Expr::col(key).equals(("s", "id")))
        .take()
}
