use chrono::SecondsFormat;
use sea_query::{PostgresQueryBuilder, SqliteQueryBuilder, Value};
use sea_query_sqlx::{SqlxBinder, SqlxValues};
use sqlx::AssertSqlSafe;

use crate::Engine;

pub trait BuildOwnerSql: SqlxBinder {
    fn build_owner_sql(&self, engine: Engine) -> (AssertSqlSafe<String>, SqlxValues) {
        let (sql, args) = match engine {
            Engine::Postgres => self.build_sqlx(PostgresQueryBuilder),
            Engine::Sqlite => self.build_sqlx(SqliteQueryBuilder),
        };
        (AssertSqlSafe(sql), args)
    }
}

impl<T: SqlxBinder> BuildOwnerSql for T {}

// Normalize bound SQLite instants to the same format as database defaults, so
// equality and ordering do not depend on SQLx's variable fractional precision.
pub fn sqlite_args(mut args: SqlxValues) -> SqlxValues {
    for value in &mut args.0.0 {
        if let Value::ChronoDateTimeUtc(time) = value {
            *value = time
                .map(|time| time.to_rfc3339_opts(SecondsFormat::Micros, true))
                .into();
        }
    }
    args
}

#[derive(Debug)]
pub struct RowsAffected(pub u64);

impl RowsAffected {
    pub const fn rows_affected(&self) -> u64 {
        self.0
    }
}

#[doc(hidden)]
#[macro_export]
macro_rules! host_finish {
    ($query:expr, execute, $executor:expr) => {
        $query
            .execute($executor)
            .await
            .map(|result| $crate::query::RowsAffected(result.rows_affected()))
    };
    ($query:expr, $method:ident, $executor:expr) => {
        $query.$method($executor).await
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! host_dispatch {
    ($source:expr, $built:expr, $query:ident, $method:ident, $pg:pat, $sqlite:pat, $executor:expr) => {{
        let (sql, args) = $built;
        match $source {
            $pg => {
                let query = sqlx::$query(sql, args);
                $crate::host_finish!(query, $method, $executor)
            }
            $sqlite => {
                let query = sqlx::$query(sql, $crate::query::sqlite_args(args));
                $crate::host_finish!(query, $method, $executor)
            }
        }
    }};
}

/// Run a store statement on the supplied Host pool.
#[macro_export]
macro_rules! query_pool {
    ($pool:expr, $statement:expr, $query:ident, $method:ident) => {{
        use $crate::query::BuildOwnerSql as _;
        let built = $statement.build_owner_sql($pool.engine());
        $crate::query_pool!(@built $pool, built, $query, $method)
    }};
    (@built $pool:expr, $built:expr, $query:ident, $method:ident) => {
        $crate::host_dispatch!(
            $pool, $built, $query, $method,
            $crate::Pool::Postgres(pool),
            $crate::Pool::Sqlite(pool),
            pool
        )
    };
}

/// Run a store statement on the caller's existing Host transaction.
#[macro_export]
macro_rules! query_tx {
    ($tx:expr, $statement:expr, $query:ident, $method:ident) => {{
        use $crate::query::BuildOwnerSql as _;
        let built = $statement.build_owner_sql($tx.engine());
        $crate::query_tx!(@built $tx, built, $query, $method)
    }};
    (@built $tx:expr, $built:expr, $query:ident, $method:ident) => {
        $crate::host_dispatch!(
            $tx, $built, $query, $method,
            $crate::Transaction::Postgres(tx),
            $crate::Transaction::Sqlite(tx, _),
            &mut **tx
        )
    };
}

#[macro_export]
macro_rules! query_read {
    ($read:expr, $statement:expr, $query:ident, $method:ident) => {{
        use $crate::query::BuildOwnerSql as _;
        let built = $statement.build_owner_sql($read.engine());
        match $read {
            $crate::Read::Pool(pool) => $crate::query_pool!(@built pool, built, $query, $method),
            $crate::Read::Transaction(tx) => $crate::query_tx!(@built tx, built, $query, $method),
        }
    }};
}
