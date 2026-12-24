use printer_engine::Selected;

use crate::database::{Engine, Pool};

pub(crate) struct Database {
    pub(crate) pool: Pool,
    _directory: Option<tempfile::TempDir>,
    _postgres: Option<test_support::Postgres>,
}

impl Database {
    pub(crate) async fn new() -> Self {
        match Selected::from_env() {
            Selected::Postgres => {
                let db = test_support::postgres().await;
                let pool = Pool::Postgres(db.pool.clone());
                assert_eq!(pool.engine(), Engine::Postgres);
                assert!(
                    sqlx::query_scalar::<_, i32>(
                        "select current_setting('server_version_num')::int"
                    )
                    .fetch_one(&db.pool)
                    .await
                    .unwrap()
                        > 0
                );
                pool.migrate().await.unwrap();
                Self {
                    pool,
                    _directory: None,
                    _postgres: Some(db),
                }
            }
            Selected::Sqlite => {
                let directory = tempfile::tempdir().unwrap();
                let pool = Pool::connect(None, &directory.path().join("machines.sqlite3"))
                    .await
                    .unwrap();
                assert_eq!(pool.engine(), Engine::Sqlite);
                let native = pool.sqlite().unwrap();
                assert!(
                    !sqlx::query_scalar::<_, String>("select sqlite_version()")
                        .fetch_one(native)
                        .await
                        .unwrap()
                        .is_empty()
                );
                pool.migrate().await.unwrap();
                Self {
                    pool,
                    _directory: Some(directory),
                    _postgres: None,
                }
            }
        }
    }
}

mod printer_engine {
    pub(super) enum Selected {
        Postgres,
        Sqlite,
    }

    impl Selected {
        pub(super) fn from_env() -> Self {
            match std::env::var("MACHINES_TEST_ENGINE") {
                Ok(value) if value == "sqlite" => Self::Sqlite,
                Ok(value) if value == "postgres" => Self::Postgres,
                Err(std::env::VarError::NotPresent) => Self::Postgres,
                value => panic!("invalid MACHINES_TEST_ENGINE: {value:?}"),
            }
        }
    }
}
