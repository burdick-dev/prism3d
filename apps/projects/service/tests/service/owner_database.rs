use project_service::{Config, Database, Pool, StartError, start_database};
use serde_json::{Value, json};
use sqlx::{error::ErrorKind, migrate::MigrateError, types::Json};
use tokio::net::TcpListener;
use uuid::Uuid;

use super::OwnerDatabase;

const BIND: &str = "127.0.0.1:0";

#[tokio::test]
async fn a_clean_database_records_the_projects_migrations_and_restarts_without_reseeding() {
    let db = OwnerDatabase::fresh().await;
    assert!(!table_exists(&db.pool, "_sqlx_migrations").await);
    let bind = BIND.parse().unwrap();
    drop(
        start_database(&db.database, bind, Config::default())
            .await
            .unwrap(),
    );
    let history = migration_history(&db.pool).await;
    let versions: Vec<_> = history
        .iter()
        .map(|(v, success, _)| (*v, *success))
        .collect();
    assert_eq!(versions, [(1, true), (2, true), (3, true)]);
    assert!(table_exists(&db.pool, "project_tier_moves").await);
    assert!(!table_exists(&db.pool, "_project_migrations").await);
    let settings = storage_settings(&db.pool).await;
    let [(revision, default, rules)] = settings.as_slice() else {
        panic!("fresh Projects should have one settings row, got {settings:?}");
    };
    assert_ne!(*revision, Uuid::nil());
    assert_eq!(*default, None);
    assert_eq!(rules.0, json!({}));

    drop(
        start_database(&db.database, bind, Config::default())
            .await
            .unwrap(),
    );
    assert_eq!(migration_history(&db.pool).await, history);
    assert_eq!(storage_settings(&db.pool).await, settings);
}

pub(super) async fn table_exists(pool: &Pool, name: &str) -> bool {
    let query = if pool.postgres().is_some() {
        "select exists (select 1 from information_schema.tables where table_schema='public' and table_name=$1)"
    } else {
        "select exists (select 1 from sqlite_schema where type='table' and name=$1)"
    };
    owner_sql!(pool, sqlx::query_scalar(query).bind(name), fetch_one).unwrap()
}

pub(super) async fn migration_history(pool: &Pool) -> Vec<(i64, bool, Vec<u8>)> {
    owner_sql!(
        pool,
        sqlx::query_as("select version, success, checksum from _sqlx_migrations order by version",),
        fetch_all
    )
    .unwrap()
}

async fn storage_settings(pool: &Pool) -> Vec<(Uuid, Option<Uuid>, Json<Value>)> {
    owner_sql!(pool, sqlx::query_as(
        "select revision, default_id, revision_rules from project_storage_settings",
    ), fetch_all).unwrap()
}

#[tokio::test]
async fn an_incompatible_projects_history_is_refused_before_binding() {
    let db = OwnerDatabase::migrated().await;
    owner_sql!(
        &db.pool,
        sqlx::query("update _sqlx_migrations set checksum=$1 where version=1").bind(&[0u8][..]),
        execute
    )
    .unwrap();
    let taken = TcpListener::bind(BIND).await.unwrap();
    let error = start_database(&db.database, taken.local_addr().unwrap(), Config::default())
        .await
        .err()
        .expect("a wrong migration checksum must prevent startup");
    assert!(
        matches!(error, StartError::Migrate(MigrateError::VersionMismatch(1))),
        "{error}"
    );
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[tokio::test]
async fn another_owners_database_is_refused_before_projects_writes_or_binds() {
    use prism3d_storage::registry::LocalRegistry;
    use project_service::Engine;

    // Host has not been ported. On SQLite exercise the actual Storage catalog
    // instead: it shares a process with Projects, but not a database.
    match super::selected_engine() {
        Engine::Postgres => {
            let host = test_support::host_database().await;
            assert_peer_is_refused(
                &Database::Postgres(host.url.clone()),
                &host.pool.clone().into(),
            )
            .await;
        }
        Engine::Sqlite => {
            let db = OwnerDatabase::fresh().await;
            LocalRegistry::sqlite(db.pool.sqlite().unwrap().clone(), Default::default())
                .await
                .unwrap();
            assert_peer_is_refused(&db.database, &db.pool).await;
        }
    }
}

async fn assert_peer_is_refused(database: &Database, pool: &Pool) {
    let history = migration_history(pool).await;
    assert!(!history.is_empty());
    let taken = TcpListener::bind(BIND).await.unwrap();
    let error = start_database(database, taken.local_addr().unwrap(), Config::default())
        .await
        .err()
        .expect("Projects must refuse a peer database before binding");
    assert!(matches!(error, StartError::SharedDatabase), "{error}");
    assert_eq!(migration_history(pool).await, history);
    assert!(!table_exists(pool, "projects").await);
}

#[tokio::test]
async fn a_partial_peer_install_is_refused_without_creating_history() {
    // No history; a Projects-looking name is not ownership. On Postgres also
    // check a relation beyond search_path; SQLite uses a persisted view.
    for view_or_other_schema in [false, true] {
        let db = OwnerDatabase::fresh().await;
        let (fixture, saved_mass) = match (db.pool.engine(), view_or_other_schema) {
            (_, false) => (
                "create table project_queue (mass int); insert into project_queue values (417)",
                "select mass from project_queue",
            ),
            (project_service::Engine::Postgres, true) => (
                "create schema inventory; create table inventory.project_members (mass int);
                 insert into inventory.project_members values (417)",
                "select mass from inventory.project_members",
            ),
            (project_service::Engine::Sqlite, true) => (
                "create view project_queue as select 417 as mass",
                "select mass from project_queue",
            ),
        };
        owner_sql!(&db.pool, sqlx::raw_sql(fixture), execute).unwrap();
        let error = start_database(&db.database, BIND.parse().unwrap(), Config::default())
            .await
            .err()
            .expect("a partial peer install must be refused");
        assert!(matches!(error, StartError::SharedDatabase), "{error}");
        assert!(!table_exists(&db.pool, "_sqlx_migrations").await);
        let mass: i32 = owner_sql!(&db.pool, sqlx::query_scalar(saved_mass), fetch_one).unwrap();
        assert_eq!(mass, 417);
    }
}

#[tokio::test]
async fn a_file_cannot_reference_a_model_from_another_project() {
    let db = OwnerDatabase::migrated().await;
    let (location, first, second, model, file) = (
        Uuid::new_v4(),
        Uuid::new_v4(),
        Uuid::new_v4(),
        Uuid::new_v4(),
        Uuid::new_v4(),
    );
    owner_sql!(&db.pool, |pool| {
        let mut tx = pool.begin().await.unwrap();
        sqlx::query("insert into project_storage_locations (id, kind, name) values ($1, 'deployment', 'Workshop Library')")
            .bind(location).execute(&mut *tx).await.unwrap();
        sqlx::query("insert into projects (id, title, location_id) values ($1, 'First', $3), ($2, 'Second', $3)")
            .bind(first).bind(second).bind(location).execute(&mut *tx).await.unwrap();
        sqlx::query("insert into project_models (id, project_id, name) values ($1, $2, 'Bracket')")
            .bind(model)
            .bind(first)
            .execute(&mut *tx)
            .await
            .unwrap();
        tx.commit().await.unwrap();
    });
    let insert = "insert into project_files (id, model_id, kind, file_name, project_id) values ($1, $2, 'source', 'bracket.step', $3)";
    let error = owner_sql!(
        &db.pool,
        sqlx::query(insert).bind(file).bind(model).bind(second),
        execute
    )
    .expect_err("the baseline must enforce project-local model assignment");
    let error = error.as_database_error().unwrap();
    assert_eq!(error.kind(), ErrorKind::ForeignKeyViolation);
    if db.pool.postgres().is_some() {
        assert_eq!(
            error.constraint(),
            Some("project_files_project_id_model_id_fkey")
        );
    }
    let inserted = owner_sql!(
        &db.pool,
        sqlx::query(insert).bind(file).bind(model).bind(first),
        execute
    )
    .unwrap();
    assert_eq!(inserted, 1);
}
