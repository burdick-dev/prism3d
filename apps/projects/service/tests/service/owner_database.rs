use project_service::{StartError, start};
use sqlx::{PgPool, migrate::MigrateError};
use tokio::net::TcpListener;
use uuid::Uuid;

#[tokio::test]
async fn a_clean_database_records_the_projects_migrations_and_restarts_without_reseeding() {
    let db = test_support::postgres().await;
    let bind = "127.0.0.1:0".parse().unwrap();
    drop(start(&db.url, bind).await.unwrap());
    let history = migration_history(&db.pool).await;
    let versions: Vec<_> = history
        .iter()
        .map(|(v, success, _)| (*v, *success))
        .collect();
    assert_eq!(versions, [(1, true), (2, true)]);
    let old_history: bool =
        sqlx::query_scalar("select to_regclass('public._project_migrations') is not null")
            .fetch_one(&db.pool)
            .await
            .unwrap();
    assert!(!old_history);
    let settings = storage_settings(&db.pool).await;
    let [(revision, default, empty_rules)] = settings.as_slice() else {
        panic!("fresh Projects should have just one settings row, got {settings:?}");
    };
    assert_ne!(*revision, Uuid::nil());
    assert_eq!((*default, *empty_rules), (None, true));

    drop(start(&db.url, bind).await.unwrap());
    assert_eq!(migration_history(&db.pool).await, history);
    assert_eq!(storage_settings(&db.pool).await, settings);
}

async fn migration_history(pool: &PgPool) -> Vec<(i64, bool, Vec<u8>)> {
    sqlx::query_as(
        "select version, success, checksum from public._sqlx_migrations order by version",
    )
    .fetch_all(pool)
    .await
    .unwrap()
}

async fn storage_settings(pool: &PgPool) -> Vec<(Uuid, Option<Uuid>, bool)> {
    sqlx::query_as(
        "select revision, default_id, revision_rules = '{}' from project_storage_settings",
    )
    .fetch_all(pool)
    .await
    .unwrap()
}

#[tokio::test]
async fn an_incompatible_projects_history_is_refused_before_binding() {
    let db = test_support::postgres().await;
    let taken = TcpListener::bind("127.0.0.1:0").await.unwrap();
    drop(
        start(&db.url, "127.0.0.1:0".parse().unwrap())
            .await
            .unwrap(),
    );
    sqlx::query(
        "update public._sqlx_migrations set checksum = decode('00', 'hex') where version = 1",
    )
    .execute(&db.pool)
    .await
    .unwrap();
    let error = start(&db.url, taken.local_addr().unwrap())
        .await
        .expect_err("a different checksum must prevent start");
    assert!(
        matches!(error, StartError::Migrate(MigrateError::VersionMismatch(1))),
        "{error}"
    );
}

#[tokio::test]
async fn the_host_database_is_refused_before_projects_writes_or_binds() {
    let host = test_support::host_database().await;
    let history = migration_history(&host.pool).await;
    assert!(!history.is_empty());
    let taken = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let error = start(&host.url, taken.local_addr().unwrap())
        .await
        .expect_err("Projects must refuse Host's database before binding");
    assert!(matches!(error, StartError::SharedDatabase), "{error}");
    assert_eq!(migration_history(&host.pool).await, history);
    let projects_created: bool =
        sqlx::query_scalar("select to_regclass('public.projects') is not null")
            .fetch_one(&host.pool)
            .await
            .unwrap();
    assert!(!projects_created);
}

#[tokio::test]
async fn a_partial_peer_install_is_refused_without_creating_history() {
    // A partial install lacks migration history. Reject unexpected relations
    // both in public (even with a Projects-like name) and outside search_path.
    for (fixture, saved_mass) in [
        (
            "create table public.project_queue (mass int); insert into public.project_queue values (417)",
            "select mass from public.project_queue",
        ),
        (
            "create schema inventory; create table inventory.project_members (mass int);
             insert into inventory.project_members values (417)",
            "select mass from inventory.project_members",
        ),
    ] {
        let peer = test_support::postgres().await;
        sqlx::raw_sql(fixture).execute(&peer.pool).await.unwrap();
        let error = start(&peer.url, "127.0.0.1:0".parse().unwrap())
            .await
            .expect_err("a partial peer install must be refused");
        assert!(matches!(error, StartError::SharedDatabase), "{error}");
        assert!(!super::has_migration_history(&peer.pool).await);
        let mass: i32 = sqlx::query_scalar(saved_mass)
            .fetch_one(&peer.pool)
            .await
            .unwrap();
        assert_eq!(mass, 417);
    }
}

#[tokio::test]
async fn a_file_cannot_reference_a_model_from_another_project() {
    let db = test_support::postgres().await;
    drop(
        start(&db.url, "127.0.0.1:0".parse().unwrap())
            .await
            .unwrap(),
    );
    let error = sqlx::query(
        "with location as (
             insert into project_storage_locations (kind, name)
             values ('deployment', 'Workshop Library') returning id
         ), first as (
             insert into projects (id, title, location_id)
             select gen_random_uuid(), 'First', id from location returning id
         ), second as (
             insert into projects (id, title, location_id)
             select gen_random_uuid(), 'Second', id from location returning id
         ), model as (
             insert into project_models (id, project_id, name)
             select gen_random_uuid(), id, 'Bracket' from first returning id
         )
         insert into project_files (id, model_id, kind, file_name, project_id)
         select gen_random_uuid(), model.id, 'source', 'bracket.step', second.id from model, second",
    )
    .execute(&db.pool)
    .await
    .expect_err("the baseline must enforce project-local model assignment");
    let error = error.as_database_error().unwrap();
    assert_eq!(error.code().as_deref(), Some("23503"));
    assert_eq!(
        error.constraint(),
        Some("project_files_project_id_model_id_fkey")
    );
}
