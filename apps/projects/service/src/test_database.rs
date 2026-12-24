use tempfile::TempDir;

use crate::{Database, Engine, Pool};

pub(crate) struct TestDatabase {
    pub(crate) pool: Pool,
    _directory: Option<TempDir>,
    _server: Option<test_support::Postgres>,
}

pub(crate) async fn database() -> TestDatabase {
    let setting = std::env::var_os("PROJECTS_TEST_ENGINE");
    let engine = parse_engine(setting.as_deref()).expect("PROJECTS_TEST_ENGINE selects one engine");
    let (database, directory, server) = match engine {
        Engine::Postgres => {
            let server = test_support::postgres().await;
            (Database::Postgres(server.url.clone()), None, Some(server))
        }
        Engine::Sqlite => {
            let directory = tempfile::tempdir().unwrap();
            let database = Database::Sqlite(directory.path().join("projects.sqlite3"));
            (database, Some(directory), None)
        }
    };
    TestDatabase {
        pool: Pool::connect(&database).await.unwrap(),
        _directory: directory,
        _server: server,
    }
}

fn parse_engine(setting: Option<&std::ffi::OsStr>) -> Option<Engine> {
    match setting {
        None => Some(Engine::Postgres),
        Some(name) if name == "postgres" => Some(Engine::Postgres),
        Some(name) if name == "sqlite" => Some(Engine::Sqlite),
        Some(_) => None,
    }
}

#[test]
fn a_misspelled_test_engine_does_not_claim_a_passing_postgres_run() {
    assert_eq!(parse_engine(None), Some(Engine::Postgres));
    assert_eq!(
        parse_engine(Some("postgres".as_ref())),
        Some(Engine::Postgres)
    );
    assert_eq!(parse_engine(Some("sqlite".as_ref())), Some(Engine::Sqlite));
    assert_eq!(parse_engine(Some("sqlite3".as_ref())), None);
}

macro_rules! sql {
    ($pool:expr, $query:ident, $sql:expr, [$($bind:expr),* $(,)?], execute) => {{
        let pool = $pool;
        if let Some(db) = pool.postgres() {
            sqlx::$query($sql)$(.bind($bind))*.execute(db).await.map(|result| result.rows_affected())
        } else {
            sqlx::$query($sql)$(.bind($bind))*.execute(pool.sqlite().unwrap()).await.map(|result| result.rows_affected())
        }
    }};
    ($pool:expr, $query:ident, $sql:expr, [$($bind:expr),* $(,)?], $method:ident) => {{
        let pool = $pool;
        if let Some(db) = pool.postgres() {
            sqlx::$query($sql)$(.bind($bind))*.$method(db).await
        } else {
            sqlx::$query($sql)$(.bind($bind))*.$method(pool.sqlite().unwrap()).await
        }
    }};
}

pub(crate) use sql;
