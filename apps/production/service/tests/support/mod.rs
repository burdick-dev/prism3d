use std::path::PathBuf;

use production_service::{StartError, Store};
use sqlx::SqlitePool;
use sqlx::sqlite::SqliteConnectOptions;

pub enum Database {
    Postgres(test_support::Postgres),
    Sqlite {
        _directory: tempfile::TempDir,
        path: PathBuf,
        pool: SqlitePool,
    },
}

impl Database {
    pub async fn fresh() -> Self {
        let engine = std::env::var_os("PRODUCTION_TEST_ENGINE");
        match engine.as_deref().and_then(std::ffi::OsStr::to_str) {
            None if engine.is_none() => Self::Postgres(test_support::postgres().await),
            Some("postgres") => Self::Postgres(test_support::postgres().await),
            Some("sqlite") => {
                let directory = tempfile::tempdir().unwrap();
                let path = directory.path().join("production.sqlite3");
                let options = SqliteConnectOptions::new()
                    .filename(&path)
                    .create_if_missing(true);
                let pool = SqlitePool::connect_with(options).await.unwrap();
                Self::Sqlite {
                    _directory: directory,
                    path,
                    pool,
                }
            }
            _ => panic!("invalid PRODUCTION_TEST_ENGINE: {engine:?}"),
        }
    }

    pub async fn open(&self) -> Result<Store, StartError> {
        match self {
            Self::Postgres(db) => Store::connect(&db.url).await,
            Self::Sqlite { path, .. } => Store::connect_sqlite(path).await,
        }
    }

    pub async fn queue_counts(&self) -> (i64, i64) {
        let sql =
            "select (select count(*) from plate_requests), (select count(*) from reservations)";
        match self {
            Self::Postgres(db) => sqlx::query_as(sql).fetch_one(&db.pool).await.unwrap(),
            Self::Sqlite { pool, .. } => sqlx::query_as(sql).fetch_one(pool).await.unwrap(),
        }
    }
}
