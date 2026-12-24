use std::process::Output;
use std::time::Duration;

use sqlx::SqlitePool;
use sqlx::sqlite::SqliteConnectOptions;
use tokio::process::Command;

use super::assert_schema;

async fn migrate(command: &mut Command) -> Output {
    tokio::time::timeout(Duration::from_secs(60), command.output())
        .await
        .unwrap()
        .unwrap()
}

#[tokio::test]
async fn workshop_migrate_only_opens_the_selected_production_owner() {
    let (host, machines) = tokio::join!(test_support::postgres(), test_support::postgres());
    let folder = tempfile::tempdir().unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_prism3d"));
    command
        .current_dir(folder.path())
        .env_clear()
        .arg("migrate")
        .env("DATABASE_URL", &host.url)
        .env("PRISM3D_MACHINES_DATABASE_URL", &machines.url)
        .env("FILAMENT_PROFILE", "without_filament")
        .env(
            "PRISM3D_HOST_GRANT_HISTORY",
            "ea80f581-86b5-404f-91a9-f2910c560534",
        )
        .kill_on_drop(true);
    if let Some(profile) = std::env::var_os("LLVM_PROFILE_FILE") {
        command.env("LLVM_PROFILE_FILE", profile);
    }

    let default_path = folder.path().join("production.sqlite3");
    let configured_path = folder.path().join("configured.sqlite3");
    command.env("PRISM3D_PRODUCTION_SQLITE_PATH", &configured_path);
    assert!(migrate(&mut command).await.status.success());
    command.env("WORKFLOW_PROFILE", "without_workflow");
    assert!(migrate(&mut command).await.status.success());
    command
        .env("WORKFLOW_PROFILE", "with_workflow")
        .env("PROJECTS_PROFILE", "without_projects");
    assert_eq!(migrate(&mut command).await.status.code(), Some(1));
    command
        .env_remove("PROJECTS_PROFILE")
        .env("PRISM3D_PRODUCTION_DATABASE_URL", "sqlite:///ignored");
    assert_eq!(migrate(&mut command).await.status.code(), Some(1));
    command.env("PRISM3D_PRODUCTION_DATABASE_URL", &host.url);
    assert_eq!(migrate(&mut command).await.status.code(), Some(1));
    assert!(!default_path.exists());
    assert!(!configured_path.exists());

    command.env_remove("PRISM3D_PRODUCTION_DATABASE_URL");
    assert!(migrate(&mut command).await.status.success());
    assert!(!default_path.exists());
    assert_production_schema(&configured_path).await;
    command.env_remove("PRISM3D_PRODUCTION_SQLITE_PATH");
    assert!(migrate(&mut command).await.status.success());
    assert_production_schema(&default_path).await;
    assert_schema(&host, [true, false, false, false]).await;
    assert_schema(&machines, [false, true, false, false]).await;
}

async fn assert_production_schema(path: &std::path::Path) {
    let pool = SqlitePool::connect_with(SqliteConnectOptions::new().filename(path))
        .await
        .unwrap();
    let tables: Vec<String> = sqlx::query_scalar(
        "select name from sqlite_schema
         where type='table' and name not like 'sqlite\\_%' escape '\\' order by name",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        tables,
        [
            "_sqlx_migrations",
            "plate_requests",
            "request_input_preparations",
            "reservations",
            "submissions",
        ]
    );
    let versions: Vec<i64> = sqlx::query_scalar("select version from _sqlx_migrations")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(versions, [1]);
}
