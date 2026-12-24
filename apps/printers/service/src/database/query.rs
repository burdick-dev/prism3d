use chrono::SecondsFormat;
use sea_query::{PostgresQueryBuilder, SqliteQueryBuilder, Value};
use sea_query_sqlx::{SqlxBinder, SqlxValues};
use sqlx::AssertSqlSafe;

use super::Engine;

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

/// Normalize bound instants to the same UTC spelling as SQLite defaults.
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
macro_rules! machines_finish {
    ($query:expr, execute, $executor:expr) => {
        $query
            .execute($executor)
            .await
            .map(|result| $crate::database::RowsAffected(result.rows_affected()))
    };
    ($query:expr, fetch, $executor:expr) => {
        $query.fetch($executor)
    };
    ($query:expr, $method:ident, $executor:expr) => {
        $query.$method($executor).await
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! machines_dispatch {
    ($source:expr, $built:expr, $query:ident, $method:ident, $pg:pat, $sqlite:pat, $executor:expr) => {{
        let (sql, args) = $built;
        match $source {
            $pg => {
                let query = sqlx::$query(sql, args);
                $crate::machines_finish!(query, $method, $executor)
            }
            $sqlite => {
                let query = sqlx::$query(sql, $crate::database::sqlite_args(args));
                $crate::machines_finish!(query, $method, $executor)
            }
        }
    }};
}

/// Render a SeaQuery statement for the Machines pool and execute it there.
#[macro_export]
macro_rules! query_pool {
    ($pool:expr, $statement:expr, $query:ident, $method:ident) => {{
        use $crate::database::query::BuildOwnerSql as _;
        let built = $statement.build_owner_sql($pool.engine());
        $crate::query_pool!(@built $pool, built, $query, $method)
    }};
    (@built $pool:expr, $built:expr, $query:ident, $method:ident) => {
        $crate::machines_dispatch!(
            $pool, $built, $query, $method,
            $crate::database::Pool::Postgres(pool),
            $crate::database::Pool::Sqlite(pool),
            pool
        )
    };
}

/// Execute on the Machines transaction that already holds the preconditions.
#[macro_export]
macro_rules! query_tx {
    ($tx:expr, $statement:expr, $query:ident, $method:ident) => {{
        use $crate::database::query::BuildOwnerSql as _;
        let built = $statement.build_owner_sql($tx.engine());
        $crate::query_tx!(@built $tx, built, $query, $method)
    }};
    (@built $tx:expr, $built:expr, $query:ident, $method:ident) => {
        $crate::machines_dispatch!(
            $tx, $built, $query, $method,
            $crate::database::Transaction::Postgres(tx),
            $crate::database::Transaction::Sqlite(tx, _),
            &mut **tx
        )
    };
}

/// Use the Machines reader supplied by the caller, including its snapshot.
#[macro_export]
macro_rules! query_read {
    ($read:expr, $statement:expr, $query:ident, $method:ident) => {{
        use $crate::database::query::BuildOwnerSql as _;
        let built = $statement.build_owner_sql($read.engine());
        match $read {
            $crate::database::Read::Pool(pool) => {
                $crate::query_pool!(@built pool, built, $query, $method)
            }
            $crate::database::Read::Transaction(tx) => {
                $crate::query_tx!(@built tx, built, $query, $method)
            }
        }
    }};
}
