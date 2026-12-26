use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use prism3d_storage::registry::LocalRegistry;
use sqlx::PgPool;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};

pub const ROOT: &str = "primary";
pub const OTHER: &str = "secondary";

#[derive(Clone, Copy)]
enum Engine {
    Sqlite,
    Postgres,
}

pub(super) enum Database {
    Sqlite(PathBuf),
    Postgres(test_support::Postgres),
}

pub struct Fixture {
    _temp: tempfile::TempDir,
    pub(super) database: Database,
    pub roots: BTreeMap<String, PathBuf>,
}

impl Fixture {
    async fn new(engine: Engine) -> Self {
        let temp = tempfile::tempdir().unwrap();
        // In particular, do not pass macOS's temporary-directory symlink.
        let base = temp.path().canonicalize().unwrap();
        let roots = [ROOT, OTHER].map(|key| {
            let path = base.join(key);
            fs::create_dir(&path).unwrap();
            (key.to_owned(), path)
        });
        let database = match engine {
            Engine::Sqlite => Database::Sqlite(base.join("storage.sqlite")),
            Engine::Postgres => Database::Postgres(test_support::postgres().await),
        };
        Self {
            _temp: temp,
            database,
            roots: roots.into(),
        }
    }

    pub async fn connect(&self) -> LocalRegistry {
        self.connect_with(self.roots.clone()).await
    }

    pub async fn connect_with(&self, roots: BTreeMap<String, PathBuf>) -> LocalRegistry {
        match &self.database {
            Database::Sqlite(path) => {
                let pool = SqlitePoolOptions::new()
                    .connect_with(
                        SqliteConnectOptions::new()
                            .filename(path)
                            .create_if_missing(true),
                    )
                    .await
                    .unwrap();
                LocalRegistry::sqlite(pool, roots).await.unwrap()
            }
            Database::Postgres(postgres) => {
                let pool = PgPool::connect(&postgres.url).await.unwrap();
                LocalRegistry::postgres(pool, roots).await.unwrap()
            }
        }
    }

    pub fn path(&self, key: &str) -> &Path {
        &self.roots[key]
    }
}

pub async fn on_both_engines(scenario: impl AsyncFn(Fixture)) {
    let run = async |engine| scenario(Fixture::new(engine).await).await;
    tokio::join!(run(Engine::Sqlite), run(Engine::Postgres));
}
