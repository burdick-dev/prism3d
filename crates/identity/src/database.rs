use prism3d_host_db::Engine;
use sea_query::{Expr, Func, IntoColumnRef, LockType, SelectStatement};
use uuid::Uuid;

/// Write transactions already reserve SQLite's only writer before reading.
pub(crate) fn lock(query: &mut SelectStatement, engine: Engine, kind: LockType) {
    if engine == Engine::Postgres {
        query.lock(kind);
    }
}

/// The nullable list stays a native array in PostgreSQL. Project it as JSON
/// for a common SQLx decoder without collapsing NULL and an empty list.
pub(crate) fn printer_ids(engine: Engine, column: impl IntoColumnRef) -> Expr {
    let column = Expr::col(column);
    match engine {
        Engine::Postgres => Func::cust("array_to_json").arg(column).into(),
        Engine::Sqlite => column,
    }
}

pub(crate) fn printer_ids_value(engine: Engine, ids: Option<Vec<Uuid>>) -> Expr {
    match engine {
        Engine::Postgres => Expr::val(ids),
        Engine::Sqlite => Expr::val(ids.map(|ids| serde_json::json!(ids))),
    }
}

/// The base is already a fixed-precision UTC instant. Shift the whole
/// seconds and retain its fractional part, which `strftime` would round.
pub(crate) fn sqlite_expiry(base: Expr, modifier: &str) -> Expr {
    Expr::cust_with_exprs(
        "strftime('%Y-%m-%dT%H:%M:%S', substr(?, 1, 19), ?) || substr(?, 20)",
        [base.clone(), Expr::val(modifier), base],
    )
}

#[cfg(test)]
mod tests {
    use chrono::{DateTime, Utc};
    use prism3d_host_db::{Pool, query_pool};
    use sea_query::{Expr, Query};
    use sqlx::SqlitePool;

    use super::sqlite_expiry;

    #[tokio::test]
    async fn sqlite_expiry_preserves_microseconds_across_midnight() {
        let pool = Pool::Sqlite(SqlitePool::connect("sqlite::memory:").await.unwrap());
        let before: DateTime<Utc> = "2030-06-30T23:55:12.999873Z".parse().unwrap();
        let select = Query::select()
            .expr(sqlite_expiry(Expr::val(before), "+5 minutes"))
            .take();
        let expiry: String = query_pool!(&pool, select, query_scalar_with, fetch_one).unwrap();
        assert_eq!(expiry, "2030-07-01T00:00:12.999873Z");
    }
}
