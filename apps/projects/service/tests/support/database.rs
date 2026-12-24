//! Fresh Projects owner databases; Storage and Production use separate fixtures.

use std::sync::Once;

use project_service::{Database, Engine, Pool};
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};

pub(crate) fn selected_engine() -> Engine {
    let value = std::env::var_os("PROJECTS_TEST_ENGINE");
    match value.as_deref().and_then(std::ffi::OsStr::to_str) {
        Some("postgres") => Engine::Postgres,
        Some("sqlite") => Engine::Sqlite,
        _ if value.is_none() => Engine::Postgres,
        _ => panic!("PROJECTS_TEST_ENGINE must be sqlite or postgres, got {value:?}"),
    }
}

pub(crate) struct OwnerDatabase {
    pub(crate) pool: Pool,
    pub(crate) database: Database,
    _storage: Storage,
}

enum Storage {
    Postgres(test_support::Postgres),
    Sqlite(tempfile::TempDir),
}

impl OwnerDatabase {
    pub(crate) async fn fresh() -> Self {
        static REPORT: Once = Once::new();
        let selected = selected_engine();
        let storage = match selected {
            Engine::Postgres => Storage::Postgres(test_support::postgres().await),
            Engine::Sqlite => Storage::Sqlite(tempfile::tempdir().unwrap()),
        };
        let (database, pool) = match &storage {
            Storage::Postgres(postgres) => (
                Database::Postgres(postgres.url.clone()),
                Pool::from(postgres.pool.clone()),
            ),
            Storage::Sqlite(dir) => {
                let path = dir.path().join("projects.sqlite3");
                let pool = SqlitePoolOptions::new()
                    .connect_with(
                        SqliteConnectOptions::new()
                            .filename(&path)
                            .create_if_missing(true)
                            .foreign_keys(true),
                    )
                    .await
                    .unwrap();
                (Database::Sqlite(path), Pool::from(pool))
            }
        };
        assert_eq!(pool.engine(), selected);
        REPORT.call_once(|| eprintln!("Projects integration fixture connected to {selected:?}"));
        Self {
            pool,
            database,
            _storage: storage,
        }
    }

    pub(crate) async fn migrated() -> Self {
        let mut owner = Self::fresh().await;
        owner.pool = Pool::connect(&owner.database).await.unwrap();
        owner
    }
}

/// Use the same SQL and native driver where possible. The expression form
/// also supports typed transactions and the few engine-specific fixtures.
#[macro_export]
macro_rules! owner_sql {
    ($pool:expr, $query:expr, execute $(,)?) => {
        $crate::owner_sql!($pool, |pool| $query
            .execute(pool)
            .await
            .map(|result| result.rows_affected()))
    };
    ($pool:expr, $query:expr, $method:ident $(,)?) => {
        $crate::owner_sql!($pool, |pool| $query.$method(pool).await)
    };
    ($pool:expr, |$executor:ident| $body:expr) => {
        match ($pool).engine() {
            project_service::Engine::Postgres => {
                let $executor = ($pool).postgres().unwrap();
                $body
            }
            project_service::Engine::Sqlite => {
                let $executor = ($pool).sqlite().unwrap();
                $body
            }
        }
    };
}
