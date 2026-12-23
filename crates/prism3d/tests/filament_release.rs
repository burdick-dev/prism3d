//! Start the shipped workshop binary over disposable owner stores.

#![cfg(unix)]

use std::{path::Path, process::Stdio, time::Duration};

use reqwest::{Client, Response, StatusCode};
use sqlx::PgPool;
use tokio::process::{Child, Command};

fn release_command() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_prism3d"));
    command.env_clear().stdin(Stdio::null()).kill_on_drop(true);
    if let Some(profile) = std::env::var_os("LLVM_PROFILE_FILE") {
        command.env("LLVM_PROFILE_FILE", profile);
    }
    command
}

fn workshop_command(workshop: &str, filament: &str, socket: &Path) -> Command {
    let mut command = release_command();
    command
        .env("DATABASE_URL", workshop)
        .env("PRISM3D_FILAMENT_DATABASE_URL", filament)
        .env("PRISM3D_FILAMENT_PROXY_SOCKET", socket)
        .env("PRISM3D_BIND", "127.0.0.1:0")
        .env("PRISM3D_PUBLIC_URL", "http://localhost:8080")
        .env(
            "PRISM3D_SESSION_KEY",
            base64::Engine::encode(&base64::engine::general_purpose::STANDARD, [81_u8; 32]),
        )
        .env("FILAMENT_CATALOG", test_support::catalog());
    command
}

#[tokio::test]
async fn the_workshop_can_validate_its_packaged_filament_catalog_without_a_database() {
    let empty = tempfile::tempdir().unwrap();
    for (folder, valid) in [(test_support::catalog(), true), (empty.path(), false)] {
        let output = release_command()
            .arg("check-filament-catalog")
            .arg(folder)
            .output()
            .await
            .unwrap();
        assert_eq!(output.status.success(), valid);
    }
}

async fn wait_ready(client: &Client, child: &mut Child, health: &str) {
    tokio::time::timeout(Duration::from_secs(20), async {
        while !ready(client, health).await {
            assert_eq!(
                child.try_wait().unwrap(),
                None,
                "workshop exited during startup"
            );
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("workshop did not open its listener");
}

async fn ready(client: &Client, health: &str) -> bool {
    client
        .get(health)
        .send()
        .await
        .is_ok_and(|r| r.status() == StatusCode::OK)
}

async fn rollback_count(pool: &PgPool) -> i64 {
    sqlx::query_scalar(
        "select xact_rollback from pg_stat_database where datname = current_database()",
    )
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn wait_for_unavailable(pool: &PgPool, before: i64) {
    // No other fixture uses this database. The failed read is an implicit
    // transaction rollback, so this barrier need not know the log wording.
    tokio::time::timeout(Duration::from_secs(10), async {
        while rollback_count(pool).await <= before {
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("wait for the process to observe the failed reverse read");
}

async fn next_invalidation(stream: &mut Response, event: &str) {
    tokio::time::timeout(Duration::from_secs(12), async {
        let mut chunks = Vec::new();
        loop {
            let chunk = stream
                .chunk()
                .await
                .unwrap()
                .expect("Machines stream closed");
            chunks.extend_from_slice(&chunk);
            let text = String::from_utf8_lossy(&chunks);
            let mut names = text.split("\n\n").flat_map(|frame| {
                frame
                    .lines()
                    .filter_map(|field| field.strip_prefix("event: "))
            });
            if names.any(|name| {
                assert_ne!(
                    name, "reset",
                    "an inventory change must not reset the whole app"
                );
                name == event
            }) {
                return;
            }
        }
    })
    .await
    .expect("Filament's committed revision did not reach its scoped view");
}

async fn create_place(pool: &PgPool, name: &str) {
    sqlx::query(
        "insert into places (id, kind, name, column_count, row_count)
         values (gen_random_uuid(), 'shelf', $1, 1, 1)",
    )
    .bind(name)
    .execute(pool)
    .await
    .unwrap();
}

async fn stop(child: &mut Child) {
    let pid = child.id().expect("running workshop").to_string();
    // Let the actual production shutdown handler run, so a coverage build can
    // also flush the child process's counters.
    assert!(
        Command::new("/bin/kill")
            .args(["-TERM", &pid])
            .status()
            .await
            .unwrap()
            .success()
    );
    assert!(
        tokio::time::timeout(Duration::from_secs(5), child.wait())
            .await
            .unwrap()
            .unwrap()
            .success()
    );
}

#[tokio::test]
async fn the_workshop_binary_recovers_the_reverse_filament_invalidation() {
    let (workshop, filament) = tokio::join!(test_support::postgres(), test_support::postgres());
    let folder = tempfile::tempdir_in(".").unwrap();
    let socket = Path::new(folder.path().file_name().unwrap()).join("workshop.sock");
    let client = Client::builder()
        .no_proxy()
        .unix_socket(socket.clone())
        .build()
        .unwrap();
    let mut child = workshop_command(&workshop.url, &filament.url, &socket)
        .spawn()
        .unwrap();
    let health = "http://localhost/api/filament/health";
    wait_ready(&client, &mut child, health).await;

    let mut events = client
        .get("http://localhost/api/printers/events")
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    let mut inventory_events = client
        .get("http://localhost/api/filament/events")
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    // The first invalidation may be startup; the second one requires a new revision
    // even though nothing in the workshop database is written.
    create_place(&filament.pool, "Fixture shelf").await;
    next_invalidation(&mut events, "filament").await;
    next_invalidation(&mut inventory_events, "printer-slots").await;
    create_place(&filament.pool, "Other shelf").await;
    next_invalidation(&mut events, "filament").await;
    next_invalidation(&mut inventory_events, "printer-slots").await;
    // Observe an unavailable owner, then restore the *same* revision.
    let before = rollback_count(&filament.pool).await;
    sqlx::query("alter table filament_inventory_history rename to unavailable_history")
        .execute(&filament.pool)
        .await
        .unwrap();
    wait_for_unavailable(&filament.pool, before).await;
    sqlx::query("alter table unavailable_history rename to filament_inventory_history")
        .execute(&filament.pool)
        .await
        .unwrap();
    next_invalidation(&mut events, "filament").await;
    next_invalidation(&mut inventory_events, "printer-slots").await;
    assert!(
        sqlx::query("select id from places")
            .execute(&workshop.pool)
            .await
            .is_err(),
        "the live workshop process must not provision the peer table"
    );
    drop(events);
    drop(inventory_events);
    stop(&mut child).await;
    // Restart without deleting the socket or either database.
    let mut restarted = workshop_command(&workshop.url, &filament.url, &socket)
        .spawn()
        .unwrap();
    wait_ready(&client, &mut restarted, health).await;
    let stock: serde_json::Value = client
        .get("http://localhost/api/filament/places")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(stock["places"][0]["name"], "Fixture shelf");
    stop(&mut restarted).await;
}

#[tokio::test]
async fn a_release_without_filament_keeps_the_workshop_but_refuses_a_filament_proxy() {
    let workshop = test_support::postgres().await;
    let production = test_support::postgres().await;
    let folder = tempfile::tempdir_in(".").unwrap();
    let socket = Path::new(folder.path().file_name().unwrap()).join("workshop.sock");
    let mut command = workshop_command(&workshop.url, "", &socket);
    let invalid = command.output().await.unwrap();
    assert_eq!(invalid.status.code(), Some(1));
    assert!(!socket.exists());
    let invalid = command
        .env_remove("PRISM3D_FILAMENT_PROXY_SOCKET")
        .env("WORKFLOW_PROFILE", "with_workflow")
        .output()
        .await
        .unwrap();
    assert_eq!(invalid.status.code(), Some(1));
    let tables: bool =
        sqlx::query_scalar("select to_regclass('public.plate_requests') is not null")
            .fetch_one(&production.pool)
            .await
            .unwrap();
    assert!(!tables);

    let reserve = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = reserve.local_addr().unwrap();
    drop(reserve);
    let mut child = command
        .env("PRISM3D_BIND", addr.to_string())
        .env("PRISM3D_PRODUCTION_DATABASE_URL", &production.url)
        .env(
            "PRISM3D_HOST_GRANT_HISTORY",
            uuid::Uuid::new_v4().to_string(),
        )
        .spawn()
        .unwrap();
    let client = Client::builder().no_proxy().build().unwrap();
    wait_ready(&client, &mut child, &format!("http://{addr}/health")).await;
    let status = client
        .get(format!("http://{addr}/api/filament/health"))
        .send()
        .await
        .unwrap()
        .status();
    assert_eq!(status, StatusCode::NOT_FOUND);
    let queue = client
        .get(format!("http://{addr}/api/production/queue"))
        .send()
        .await
        .unwrap();
    assert_eq!(queue.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(queue.headers()["cache-control"], "private, no-store");
    let stored: i64 = sqlx::query_scalar("select count(*) from plate_requests")
        .fetch_one(&production.pool)
        .await
        .unwrap();
    assert_eq!(stored, 0);
    stop(&mut child).await;
}

#[tokio::test]
async fn a_release_without_workflow_does_not_open_the_production_database_or_route() {
    let workshop = test_support::postgres().await;
    let production = test_support::postgres().await;
    let reserve = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = reserve.local_addr().unwrap();
    drop(reserve);
    let mut child = workshop_command(&workshop.url, "", Path::new("unused.sock"))
        .env_remove("PRISM3D_FILAMENT_PROXY_SOCKET")
        .env("PRISM3D_BIND", addr.to_string())
        .env("PROJECTS_PROFILE", "with_projects")
        .env("WORKFLOW_PROFILE", "without_workflow")
        .env("PRISM3D_PRODUCTION_DATABASE_URL", &production.url)
        .spawn()
        .unwrap();
    let client = Client::builder().no_proxy().build().unwrap();
    wait_ready(&client, &mut child, &format!("http://{addr}/health")).await;
    let omitted = client
        .get(format!("http://{addr}/api/production/queue"))
        .send()
        .await
        .unwrap();
    assert_eq!(omitted.status(), StatusCode::NOT_FOUND);
    let initialized: bool =
        sqlx::query_scalar("select to_regclass('public.plate_requests') is not null")
            .fetch_one(&production.pool)
            .await
            .unwrap();
    assert!(!initialized);
    stop(&mut child).await;
}

#[tokio::test]
async fn the_workshop_does_not_open_ingress_with_an_unusable_filament_database() {
    let (workshop, wrong_owner) = tokio::join!(test_support::postgres(), test_support::postgres());
    filament_service::migrate_standalone(&wrong_owner.pool)
        .await
        .unwrap();
    let folder = tempfile::tempdir_in(".").unwrap();
    let socket = Path::new(folder.path().file_name().unwrap()).join("workshop.sock");
    for database in ["not-a-postgres-url", wrong_owner.url.as_str()] {
        let output = tokio::time::timeout(
            Duration::from_secs(15),
            workshop_command(&workshop.url, database, &socket).output(),
        )
        .await
        .expect("an unusable Filament store must not start serving")
        .unwrap();
        assert_eq!(output.status.code(), Some(1));
        assert!(!socket.exists());
    }
    filament_service::migrate_standalone(&wrong_owner.pool)
        .await
        .expect("the incorrectly selected inventory remains a valid standalone database");
}

#[tokio::test]
async fn a_shared_library_is_refused_without_modifying_data_or_migration_history() {
    let (workshop, filament) = tokio::join!(
        test_support::migrated_by_prism3d(),
        test_support::postgres(),
    );
    let mut projects = sqlx::migrate!("../../apps/projects/service/migrations");
    projects.dangerous_set_table_name("_project_migrations");
    projects.run(&workshop.pool).await.unwrap();
    sqlx::query(
        "with location as (
            insert into project_storage_locations (name, kind)
            values ('Legacy fixture', 'deployment') returning id
         )
         insert into projects (id, title, location_id)
         select gen_random_uuid(), 'Saved bracket', id from location",
    )
    .execute(&workshop.pool)
    .await
    .unwrap();
    let read = || async {
        let history: Vec<(String, i64, Vec<u8>)> = sqlx::query_as(
            "select 'workshop', version, checksum from _sqlx_migrations
             union all select 'projects', version, checksum from _project_migrations order by 1, 2",
        )
        .fetch_all(&workshop.pool)
        .await
        .unwrap();
        let library: Vec<(uuid::Uuid, String, uuid::Uuid)> =
            sqlx::query_as("select id, title, location_id from projects")
                .fetch_all(&workshop.pool)
                .await
                .unwrap();
        (history, library)
    };
    let prior = read().await;
    assert_eq!(prior.1[0].1, "Saved bracket");
    let error = prism3d::migrate(&workshop.pool).await.unwrap_err();
    assert!(
        matches!(error, sqlx::migrate::MigrateError::Execute(ref source)
            if source.as_database_error().and_then(|e| e.code()).as_deref() == Some("55000")),
        "{error}"
    );

    let folder = tempfile::tempdir_in(".").unwrap();
    let socket = Path::new(folder.path().file_name().unwrap()).join("workshop.sock");
    for args in [&["migrate"][..], &[]] {
        let output = tokio::time::timeout(
            Duration::from_secs(15),
            workshop_command(&workshop.url, &filament.url, &socket)
                .args(args)
                .output(),
        )
        .await
        .expect("the workshop must refuse before serving")
        .unwrap();
        assert_eq!(output.status.code(), Some(1));
    }
    assert!(!socket.exists());
    assert_eq!(read().await, prior);
    let untouched: bool =
        sqlx::query_scalar("select to_regclass('public._filament_migrations') is null")
            .fetch_one(&filament.pool)
            .await
            .unwrap();
    assert!(untouched);
}

#[tokio::test]
async fn a_shared_workshop_is_refused_before_startup_changes_either_store() {
    let (legacy, filament) = tokio::join!(test_support::postgres(), test_support::postgres());
    sqlx::migrate!("./migration-history")
        .run_to(1, &legacy.pool)
        .await
        .unwrap();
    sqlx::query("insert into spools (id, remaining_weight_grams) values (gen_random_uuid(), 417)")
        .execute(&legacy.pool)
        .await
        .unwrap();
    let prior = shared_workshop(&legacy.pool).await;
    assert!(matches!(
        prism3d::migrate(&legacy.pool).await,
        Err(sqlx::migrate::MigrateError::VersionMissing(1))
    ));
    let folder = tempfile::tempdir_in(".").unwrap();
    let socket = Path::new(folder.path().file_name().unwrap()).join("workshop.sock");
    for arguments in [vec!["migrate"], vec![]] {
        let output = tokio::time::timeout(
            Duration::from_secs(15),
            workshop_command(&legacy.url, &filament.url, &socket)
                .args(arguments)
                .output(),
        )
        .await
        .expect("a legacy release must not start serving")
        .unwrap();
        assert_eq!(output.status.code(), Some(1));
    }
    assert!(!socket.exists());
    assert_eq!(shared_workshop(&legacy.pool).await, prior);
    let untouched: bool = sqlx::query_scalar(
        "select not exists (select from pg_tables where schemaname = current_schema())",
    )
    .fetch_one(&filament.pool)
    .await
    .unwrap();
    assert!(untouched);
}

async fn shared_workshop(pool: &PgPool) -> (i32, Vec<(i64, Vec<u8>)>) {
    let grams = sqlx::query_scalar("select remaining_weight_grams::int from spools")
        .fetch_one(pool)
        .await
        .unwrap();
    let history = sqlx::query_as("select version, checksum from _sqlx_migrations order by version")
        .fetch_all(pool)
        .await
        .unwrap();
    (grams, history)
}
