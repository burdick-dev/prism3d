//! A fresh Filament owner database. Host and Machines use their own Postgres fixtures.

use std::{ffi::OsString, path::Path, sync::Once};

use filament_service::{Database, Engine};

const SQLITE_FILE: &str = "filament.sqlite";

/// Read the selected owner engine without starting a fixture.
pub fn selected_engine() -> Engine {
    selected(std::env::var_os("FILAMENT_TEST_ENGINE"))
}

fn selected(value: Option<OsString>) -> Engine {
    match value.as_deref().and_then(std::ffi::OsStr::to_str) {
        Some("postgres") => Engine::Postgres,
        Some("sqlite") => Engine::Sqlite,
        _ if value.is_none() => Engine::Postgres,
        _ => panic!("FILAMENT_TEST_ENGINE must be either sqlite or postgres, got {value:?}"),
    }
}

enum Storage {
    Postgres(test_support::Postgres),
    Sqlite(tempfile::TempDir),
}

impl Storage {
    async fn connect(&self) -> Database {
        match self {
            Self::Postgres(postgres) => Database::connect(Some(&postgres.url), Path::new("")).await,
            Self::Sqlite(directory) => {
                Database::connect(None, &directory.path().join(SQLITE_FILE)).await
            }
        }
        .expect("connect to the selected disposable owner database")
    }
}

/// Holds the database open and removes the SQLite file and its sidecars on drop.
pub struct OwnerDatabase {
    pub pool: Database,
    storage: Storage,
}

impl OwnerDatabase {
    pub async fn fresh() -> Self {
        let selected = selected_engine();
        let storage = match selected {
            Engine::Postgres => Storage::Postgres(test_support::inventory_fixture().await),
            Engine::Sqlite => {
                Storage::Sqlite(tempfile::tempdir().expect("disposable SQLite directory"))
            }
        };
        let pool = match &storage {
            // `test_support::postgres` already verified the new database.
            // Do not keep another idle pool on the same disposable server.
            Storage::Postgres(postgres) => postgres.pool.clone().into(),
            Storage::Sqlite(_) => storage.connect().await,
        };
        let fixture = Self { pool, storage };
        fixture.assert_engine(selected).await;
        fixture
    }

    /// Reopen the same storage, with no live connection or in-memory state from the old pool.
    pub async fn reopen(&mut self) {
        self.close().await;
        self.pool = self.storage.connect().await;
    }

    pub fn setting(&self, name: &str) -> Option<String> {
        match (&self.storage, name) {
            (Storage::Postgres(postgres), "PRISM3D_FILAMENT_DATABASE_URL") => {
                Some(postgres.url.clone())
            }
            (Storage::Sqlite(directory), "PRISM3D_FILAMENT_SQLITE_PATH") => Some(
                directory
                    .path()
                    .join(SQLITE_FILE)
                    .to_str()
                    .expect("disposable SQLite path is UTF-8")
                    .to_owned(),
            ),
            _ => None,
        }
    }

    /// Close all owner connections to exercise dependency failure.
    pub async fn close(&self) {
        match &self.pool {
            Database::Postgres(pool) => pool.close().await,
            Database::Sqlite(pool) => pool.close().await,
        }
    }

    async fn assert_engine(&self, selected: Engine) {
        static REPORT: Once = Once::new();
        assert_eq!(self.pool.engine(), selected);
        let connected = match &self.pool {
            Database::Postgres(pool) => {
                let version: i32 =
                    sqlx::query_scalar("select current_setting('server_version_num')::int")
                        .fetch_one(pool)
                        .await
                        .expect("Postgres connection reports its server version");
                assert!(version > 0);
                Engine::Postgres
            }
            Database::Sqlite(pool) => {
                let version: String = sqlx::query_scalar("select sqlite_version()")
                    .fetch_one(pool)
                    .await
                    .expect("SQLite connection reports its library version");
                assert!(!version.is_empty());
                let Storage::Sqlite(directory) = &self.storage else {
                    panic!("the SQLite fixture must own its files");
                };
                let path: String =
                    sqlx::query_scalar("select file from pragma_database_list where name = 'main'")
                        .fetch_one(pool)
                        .await
                        .expect("SQLite connection reports its persistent main file");
                assert_eq!(
                    Path::new(&path).canonicalize().unwrap(),
                    directory.path().join(SQLITE_FILE).canonicalize().unwrap()
                );
                Engine::Sqlite
            }
        };
        assert_eq!(connected, selected);
        REPORT.call_once(|| eprintln!("Filament integration fixture connected to {connected:?}"));
    }
}

/// Compile fixture queries against SQLx's native types, not an emulated backend.
/// Use the expression form only when the two engines need different SQL or transaction handling.
#[macro_export]
macro_rules! owner_sql {
    ($db:expr, |$time:ident| $query:expr, execute) => {
        $crate::owner_sql!($db, |pool, $time| $query
            .execute(pool)
            .await
            .map(|result| result.rows_affected()))
    };
    ($db:expr, |$time:ident| $query:expr, $fetch:ident) => {
        $crate::owner_sql!($db, |pool, $time| $query.$fetch(pool).await)
    };
    ($db:expr, $query:expr, execute) => {
        $crate::owner_sql!($db, |pool| $query
            .execute(pool)
            .await
            .map(|result| result.rows_affected()))
    };
    ($db:expr, $query:expr, $fetch:ident) => {
        $crate::owner_sql!($db, |pool| $query.$fetch(pool).await)
    };
    ($db:expr, |$pool:ident| $query:expr) => {
        match $db {
            filament_service::Database::Postgres($pool) => $query,
            filament_service::Database::Sqlite($pool) => $query,
        }
    };
    ($db:expr, |$pool:ident, $time:ident| $query:expr) => {
        match $db {
            filament_service::Database::Postgres($pool) => {
                let $time = |at: chrono::DateTime<chrono::Utc>| at;
                $query
            }
            filament_service::Database::Sqlite($pool) => {
                let $time = |at: chrono::DateTime<chrono::Utc>| {
                    at.to_rfc3339_opts(chrono::SecondsFormat::Micros, true)
                };
                $query
            }
        }
    };
}
