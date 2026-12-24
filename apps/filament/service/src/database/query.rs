use chrono::SecondsFormat;
use sea_query::Value;
use sea_query_sqlx::SqlxValues;
use sqlx::{
    ColumnIndex, Decode, Postgres, Row as _, Sqlite, Type, postgres::PgRow, sqlite::SqliteRow,
};

/// SQLx's default SQLite timestamp encoding has variable precision and an
/// offset. A single UTC spelling is required for text ordering and equality.
pub(crate) fn sqlite_args(mut args: SqlxValues) -> SqlxValues {
    for value in &mut args.0.0 {
        if let Value::ChronoDateTimeUtc(time) = value {
            *value = time
                .map(|time| time.to_rfc3339_opts(SecondsFormat::Micros, true))
                .into();
        }
    }
    args
}

pub(crate) struct RowsAffected(pub u64);

impl RowsAffected {
    pub(crate) fn rows_affected(&self) -> u64 {
        self.0
    }
}

pub(crate) enum Row {
    Postgres(PgRow),
    Sqlite(SqliteRow),
}

impl Row {
    pub(crate) fn try_get<'r, T, I>(&'r self, index: I) -> sqlx::Result<T>
    where
        I: ColumnIndex<PgRow> + ColumnIndex<SqliteRow>,
        T: Decode<'r, Postgres> + Decode<'r, Sqlite> + Type<Postgres> + Type<Sqlite>,
    {
        match self {
            Self::Postgres(row) => row.try_get(index),
            Self::Sqlite(row) => row.try_get(index),
        }
    }
}

// Like Storage's with_pool!, dispatch only at execution so the store owns one
// statement and the executor is the pool or transaction the caller supplied.
macro_rules! finish {
    ($query:expr, $kind:ident, $name:ident, execute, $executor:expr) => {
        $query
            .execute($executor)
            .await
            .map(|result| $crate::database::RowsAffected(result.rows_affected()))
    };
    ($query:expr, $kind:ident, query_with, fetch_one, $executor:expr) => {
        $query
            .fetch_one($executor)
            .await
            .map($crate::database::Row::$kind)
    };
    ($query:expr, $kind:ident, query_with, fetch_optional, $executor:expr) => {
        $query
            .fetch_optional($executor)
            .await
            .map(|row| row.map($crate::database::Row::$kind))
    };
    ($query:expr, $kind:ident, query_with, fetch_all, $executor:expr) => {
        $query.fetch_all($executor).await.map(|rows| {
            rows.into_iter()
                .map($crate::database::Row::$kind)
                .collect::<Vec<_>>()
        })
    };
    ($query:expr, $kind:ident, $name:ident, $method:ident, $executor:expr) => {
        $query.$method($executor).await
    };
}
pub(crate) use finish;

macro_rules! dispatch {
    ($source:expr, $statement:expr, $query:ident, $method:ident, $pg:pat, $sqlite:pat, $executor:expr) => {{
        use sea_query_sqlx::SqlxBinder as _;
        let (sql, args) = match $source.engine() {
            $crate::database::Engine::Postgres => {
                $statement.build_sqlx(sea_query::PostgresQueryBuilder)
            }
            $crate::database::Engine::Sqlite => {
                $statement.build_sqlx(sea_query::SqliteQueryBuilder)
            }
        };
        let sql = sqlx::AssertSqlSafe(sql);
        match $source {
            $pg => {
                let query = sqlx::$query(sql, args);
                $crate::database::query::finish!(query, Postgres, $query, $method, $executor)
            }
            $sqlite => {
                let query = sqlx::$query(sql, $crate::database::sqlite_args(args));
                $crate::database::query::finish!(query, Sqlite, $query, $method, $executor)
            }
        }
    }};
}
pub(crate) use dispatch;

macro_rules! query_pool {
    ($pool:expr, $statement:expr, $query:ident, $method:ident) => {
        $crate::database::query::dispatch!(
            $pool,
            $statement,
            $query,
            $method,
            $crate::database::Pool::Postgres(pool),
            $crate::database::Pool::Sqlite(pool),
            pool
        )
    };
}
pub(crate) use query_pool;

macro_rules! query_tx {
    ($tx:expr, $statement:expr, $query:ident, $method:ident) => {
        $crate::database::query::dispatch!(
            $tx,
            $statement,
            $query,
            $method,
            $crate::database::Transaction::Postgres(tx),
            $crate::database::Transaction::Sqlite(tx, _),
            &mut **tx
        )
    };
}
pub(crate) use query_tx;

macro_rules! query_read {
    ($read:expr, $statement:expr, $query:ident, $method:ident) => {
        match $read {
            $crate::database::Read::Pool(pool) => {
                $crate::database::query_pool!(pool, $statement, $query, $method)
            }
            $crate::database::Read::Transaction(tx) => {
                $crate::database::query_tx!(tx, $statement, $query, $method)
            }
        }
    };
}
pub(crate) use query_read;
