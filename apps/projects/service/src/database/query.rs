use chrono::SecondsFormat;
use sea_query::{PostgresQueryBuilder, SqliteQueryBuilder, Value};
use sea_query_sqlx::{SqlxBinder, SqlxValues};
use sqlx::AssertSqlSafe;

use super::Engine;

pub(crate) trait BuildOwnerSql: SqlxBinder {
    fn build_owner_sql(&self, engine: Engine) -> (AssertSqlSafe<String>, SqlxValues) {
        let (sql, args) = match engine {
            Engine::Postgres => self.build_sqlx(PostgresQueryBuilder),
            Engine::Sqlite => {
                let (sql, args) = self.build_sqlx(SqliteQueryBuilder);
                (sql, sqlite_args(args))
            }
        };
        (AssertSqlSafe(sql), args)
    }
}

impl<T: SqlxBinder> BuildOwnerSql for T {}

fn sqlite_args(mut args: SqlxValues) -> SqlxValues {
    for value in &mut args.0.0 {
        if let Value::ChronoDateTimeUtc(time) = value {
            *value = time
                .map(|time| time.to_rfc3339_opts(SecondsFormat::Micros, true))
                .into();
        }
    }
    args
}

pub(crate) struct RowsAffected(pub(crate) u64);

impl RowsAffected {
    pub(crate) fn rows_affected(&self) -> u64 {
        self.0
    }
}

macro_rules! finish {
    ($query:expr, $api:ident, execute, $db:expr) => {
        $query
            .execute($db)
            .await
            .map(|result| $crate::database::query::RowsAffected(result.rows_affected()))
    };
    ($query:expr, query_with, fetch_optional, $db:expr) => {
        $query.fetch_optional($db).await.map(|row| row.map(|_| ()))
    };
    ($query:expr, $api:ident, fetch, $db:expr) => {
        $query.fetch($db)
    };
    ($query:expr, $api:ident, $operation:ident, $db:expr) => {
        $query.$operation($db).await
    };
}
pub(crate) use finish;

macro_rules! query_pool {
    ($pool:expr, $statement:expr, $api:ident, $operation:ident) => {{
        use $crate::database::query::BuildOwnerSql as _;
        let pool = $pool;
        let built = $statement.build_owner_sql(pool.engine());
        $crate::database::query::query_pool!(@built pool, built, $api, $operation)
    }};
    (@built $pool:expr, $built:expr, $api:ident, $operation:ident) => {{
        let (sql, args) = $built;
        match $pool {
            $crate::database::Pool::Postgres(pool) => {
                let query = sqlx::$api(sql, args);
                $crate::database::query::finish!(query, $api, $operation, pool)
            }
            $crate::database::Pool::Sqlite(owner) => {
                let query = sqlx::$api(sql, args);
                $crate::database::query::finish!(query, $api, $operation, &owner.pool)
            }
        }
    }};
}
pub(crate) use query_pool;

macro_rules! query_tx {
    ($tx:expr, $statement:expr, $api:ident, $operation:ident) => {{
        use $crate::database::query::BuildOwnerSql as _;
        let built = $statement.build_owner_sql($tx.engine());
        $crate::database::query::query_tx!(@built $tx, built, $api, $operation)
    }};
    (@built $tx:expr, $built:expr, $api:ident, $operation:ident) => {{
        let (sql, args) = $built;
        match $tx {
            $crate::database::Transaction::Postgres(tx) => {
                let query = sqlx::$api(sql, args);
                $crate::database::query::finish!(query, $api, $operation, &mut **tx)
            }
            $crate::database::Transaction::Sqlite(tx) => {
                let query = sqlx::$api(sql, args);
                $crate::database::query::local!(tx, query, $api, $operation)
            }
        }
    }};
}
pub(crate) use query_tx;

macro_rules! local {
    ($tx:ident, $query:ident, $api:ident, fetch) => {{
        match $tx.connection() {
            Ok(connection) => $query.fetch(connection),
            Err(error) => Box::pin(futures_util::stream::once(async { Err(error) })),
        }
    }};
    ($tx:ident, $query:ident, $api:ident, $operation:ident) => {{
        match $tx.connection() {
            Ok(connection) => {
                $crate::database::query::finish!($query, $api, $operation, connection)
            }
            Err(error) => Err(error),
        }
    }};
}
pub(crate) use local;

macro_rules! query_read {
    ($source:expr, $statement:expr, $api:ident, $operation:ident) => {{
        use $crate::database::query::BuildOwnerSql as _;
        let source = $source;
        let built = $statement.build_owner_sql(source.engine());
        match source {
            $crate::database::Read::Pool(pool) => {
                $crate::database::query::query_pool!(@built pool, built, $api, $operation)
            }
            $crate::database::Read::Transaction(tx) => {
                $crate::database::query::query_tx!(@built tx, built, $api, $operation)
            }
        }
    }};
}
pub(crate) use query_read;
