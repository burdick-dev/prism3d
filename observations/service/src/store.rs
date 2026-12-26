//! SQLx keeps native codecs on both engines. Only the pool and SQL dialect vary.

use prism3d_contracts::observations::measurements_v1::{Capability, Series};
use sea_query::{Expr, ExprTrait, Query, SelectStatement};
use uuid::Uuid;

#[derive(Clone)]
pub(super) enum Store {
    Sqlite(sqlx::SqlitePool),
    Postgres(sqlx::PgPool),
}

macro_rules! with_pool {
    ($store:expr, |$pool:ident, $builder:ident| $body:block) => {
        match $store {
            Store::Sqlite($pool) => {
                let $builder = || sea_query::SqliteQueryBuilder;
                $body
            }
            Store::Postgres($pool) => {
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

mod read;
mod record;
mod start;
mod write;

pub use start::StartError;

const SERIES: &str = "observation_series";
const SOURCES: &str = "observation_sources";
const SAMPLES: &str = "observations";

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
    let counts = series_row(series)
        .columns(["id", "tail", "replay_floor"])
        .take();
    Query::select()
        .expr_as(Expr::col("tail").max().if_null(0_i64), "tail")
        .expr_as(Expr::col("replay_floor").max().if_null(0_i64), "floor")
        .expr_as(Expr::col("position").count(), "retained")
        .expr_as(Expr::col("position").max().if_null(0_i64), "last")
        .from_subquery(counts, "s")
        .left_join(SAMPLES, Expr::col("series_id").equals(("s", "id")))
        .take()
}
