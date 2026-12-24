use std::path::Path;
use std::sync::Once;

use printer_service::database::{Engine, Pool};
use tokio::process::Command;

pub const DATABASE_URL: &str = "PRISM3D_MACHINES_DATABASE_URL";
pub const SQLITE_PATH: &str = "PRISM3D_MACHINES_SQLITE_PATH";
pub const SQLITE_FILE: &str = "machines.sqlite3";

enum Storage {
    Postgres(test_support::Postgres),
    Sqlite(tempfile::TempDir),
}

pub fn selected_engine() -> Engine {
    let value = std::env::var_os("MACHINES_TEST_ENGINE");
    match value.as_deref().and_then(std::ffi::OsStr::to_str) {
        Some("postgres") => Engine::Postgres,
        Some("sqlite") => Engine::Sqlite,
        _ if value.is_none() => Engine::Postgres,
        _ => panic!("MACHINES_TEST_ENGINE must be postgres or sqlite, got {value:?}"),
    }
}

/// Owns a disposable migrated Machines database; keeps the container or SQLite file alive.
pub struct MachinesDatabase {
    pub pool: Pool,
    storage: Storage,
}

impl MachinesDatabase {
    pub async fn new() -> Self {
        let fixture = Self::empty().await;
        fixture.pool.migrate().await.expect("migrate Machines");
        fixture
    }

    /// Let executable tests prove that startup or the migrate command creates the schema.
    pub async fn empty() -> Self {
        let engine = selected_engine();
        let (storage, pool) = match engine {
            Engine::Postgres => {
                let db = test_support::postgres().await;
                let pool = Pool::Postgres(db.pool.clone());
                (Storage::Postgres(db), pool)
            }
            Engine::Sqlite => {
                let directory = tempfile::tempdir().expect("disposable Machines SQLite directory");
                let pool = Pool::connect(None, &directory.path().join(SQLITE_FILE))
                    .await
                    .expect("connect to disposable Machines SQLite");
                (Storage::Sqlite(directory), pool)
            }
        };
        assert_eq!(pool.engine(), engine);
        let actual = assert_native_engine(&pool).await;
        assert_eq!(actual, engine);
        if let (Storage::Sqlite(directory), Pool::Sqlite(sqlite)) = (&storage, &pool) {
            let file: String =
                sqlx::query_scalar("select file from pragma_database_list where name = 'main'")
                    .fetch_one(sqlite)
                    .await
                    .unwrap();
            assert_eq!(
                Path::new(&file).canonicalize().unwrap(),
                directory.path().join(SQLITE_FILE).canonicalize().unwrap()
            );
        }
        static REPORT: Once = Once::new();
        REPORT.call_once(|| eprintln!("Machines integration fixture connected to {actual:?}"));
        Self { pool, storage }
    }

    /// Point a child process at the same storage, regardless of the caller's environment.
    pub fn configure(&self, command: &mut Command) {
        command.env_remove(DATABASE_URL).env_remove(SQLITE_PATH);
        match &self.storage {
            Storage::Postgres(db) => command.env(DATABASE_URL, &db.url),
            Storage::Sqlite(directory) => {
                command.env(SQLITE_PATH, directory.path().join(SQLITE_FILE))
            }
        };
    }
}

pub async fn assert_native_engine(pool: &Pool) -> Engine {
    match pool {
        Pool::Postgres(pool) => {
            let version: i32 =
                sqlx::query_scalar("select current_setting('server_version_num')::int")
                    .fetch_one(pool)
                    .await
                    .unwrap();
            assert!(version > 0);
            Engine::Postgres
        }
        Pool::Sqlite(pool) => {
            let version: String = sqlx::query_scalar("select sqlite_version()")
                .fetch_one(pool)
                .await
                .unwrap();
            assert!(!version.is_empty());
            Engine::Sqlite
        }
    }
}

pub async fn has_relation(pool: &Pool, name: &str) -> bool {
    crate::machines_sql!(
        pool,
        |pg| sqlx::query_scalar("select to_regclass($1) is not null")
            .bind(name)
            .fetch_one(pg)
            .await,
        |local| sqlx::query_scalar("select exists (select 1 from sqlite_schema where name = $1)")
            .bind(name)
            .fetch_one(local)
            .await
    )
    .unwrap()
}

pub async fn has_column(pool: &Pool, relation: &str, name: &str) -> bool {
    crate::machines_sql!(
        pool,
        |pg| sqlx::query_scalar(
            "select exists (select 1 from information_schema.columns
             where table_schema = 'public' and table_name = $1 and column_name = $2)",
        )
        .bind(relation)
        .bind(name)
        .fetch_one(pg)
        .await,
        |local| sqlx::query_scalar(
            "select exists (select 1 from pragma_table_info($1) where name = $2)",
        )
        .bind(relation)
        .bind(name)
        .fetch_one(local)
        .await
    )
    .unwrap()
}

/// SQLx checks the statement and values against each native backend at compile time.
/// The closure form handles fixture SQL that is genuinely engine-specific.
#[macro_export]
macro_rules! machines_sql {
    ($db:expr, |$pool:ident| $pg:expr, |$local:ident| $sqlite:expr) => {
        match $db {
            printer_service::database::Pool::Postgres($pool) => $pg,
            printer_service::database::Pool::Sqlite($local) => $sqlite,
        }
    };
    ($db:expr, |$pool:ident| $query:expr) => {
        $crate::machines_sql!($db, |$pool| $query, |$pool| $query)
    };
    ($db:expr, |$pool:ident, $time:ident| $query:expr) => {
        $crate::machines_sql!(
            $db,
            |$pool| {
                let $time = |at: chrono::DateTime<chrono::Utc>| at;
                $query
            },
            |$pool| {
                let $time = |at: chrono::DateTime<chrono::Utc>| {
                    at.to_rfc3339_opts(chrono::SecondsFormat::Micros, true)
                };
                $query
            }
        )
    };
    ($db:expr, |$time:ident| $query:expr, execute) => {
        $crate::machines_sql!($db, |pool, $time| $query
            .execute(pool)
            .await
            .map(|result| result.rows_affected()))
    };
    ($db:expr, |$time:ident| $query:expr, $fetch:ident) => {
        $crate::machines_sql!($db, |pool, $time| $query.$fetch(pool).await)
    };
    ($db:expr, $query:expr, execute) => {
        $crate::machines_sql!($db, |pool| $query
            .execute(pool)
            .await
            .map(|result| result.rows_affected()))
    };
    ($db:expr, $query:expr, $fetch:ident) => {
        $crate::machines_sql!($db, |pool| $query.$fetch(pool).await)
    };
}
