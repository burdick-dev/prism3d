use crate::database::{Engine, Pool};

pub(crate) struct Database {
    pub(crate) pool: Pool,
    _directory: Option<tempfile::TempDir>,
    _postgres: Option<test_support::Postgres>,
}

impl Database {
    pub(crate) async fn new() -> Self {
        Self::start(selected_engine()).await
    }

    pub(crate) async fn start(selected: Engine) -> Self {
        match selected {
            Engine::Postgres => {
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
            Engine::Sqlite => {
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

fn selected_engine() -> Engine {
    match std::env::var("MACHINES_TEST_ENGINE") {
        Ok(value) if value == "sqlite" => Engine::Sqlite,
        Ok(value) if value == "postgres" => Engine::Postgres,
        Err(std::env::VarError::NotPresent) => Engine::Postgres,
        value => panic!("invalid MACHINES_TEST_ENGINE: {value:?}"),
    }
}

#[tokio::test]
async fn migration_refuses_a_database_with_peer_relations() {
    let db = Database::new().await;
    // Simulate a misconfigured destination without opening a peer owner pool.
    match &db.pool {
        Pool::Postgres(pool) => sqlx::raw_sql("create table project_models (id integer)")
            .execute(pool)
            .await
            .map(drop),
        Pool::Sqlite(pool) => sqlx::raw_sql("create table project_models (id integer)")
            .execute(pool)
            .await
            .map(drop),
    }
    .unwrap();
    assert!(matches!(
        db.pool.migrate().await,
        Err(crate::database::MigrationError::SharedDatabase)
    ));
}

#[tokio::test]
async fn a_closed_owner_cannot_reopen_its_file_through_the_placement_path() {
    let db = Database::new().await;
    db.pool.close().await;
    assert!(matches!(
        db.pool.begin_nowait().await,
        Err(sqlx::Error::PoolClosed)
    ));
}
