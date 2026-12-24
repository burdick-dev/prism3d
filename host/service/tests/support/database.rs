use prism3d_host::HostPool;
use test_support::HostDatabase;

pub async fn database() -> HostDatabase {
    HostDatabase::start().await
}

pub async fn close(pool: &HostPool) {
    match pool {
        HostPool::Postgres(pool) => pool.close().await,
        HostPool::Sqlite(pool) => pool.close().await,
    }
}

// Test-only SQL for fixture setup and inspection. Keep the requested SQLx
// engine native, including when these queries intentionally break the schema.
macro_rules! fixture_query {
    ($pool:expr, $query:ident, $method:ident, $sql:literal $(, $value:expr)* $(,)?) => {{
        match $pool {
            prism3d_host::HostPool::Postgres(pool) => {
                sqlx::$query($sql)$(.bind($value))*.$method(pool).await
            }
            prism3d_host::HostPool::Sqlite(pool) => {
                sqlx::$query($sql)$(.bind($value))*.$method(pool).await
            }
        }
    }};
    (execute, $pool:expr, $sql:literal $(, $value:expr)* $(,)?) => {{
        match $pool {
            prism3d_host::HostPool::Postgres(pool) => {
                sqlx::query($sql)$(.bind($value))*.execute(pool).await.map(|r| r.rows_affected())
            }
            prism3d_host::HostPool::Sqlite(pool) => {
                sqlx::query($sql)$(.bind($value))*.execute(pool).await.map(|r| r.rows_affected())
            }
        }
    }};
}
pub(crate) use fixture_query;
