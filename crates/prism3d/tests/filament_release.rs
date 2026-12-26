//! Start the shipped workshop binary over disposable owner stores.

#![cfg(unix)]

use std::{path::Path, process::Stdio, time::Duration};

use reqwest::{Client, Response, StatusCode};
use sqlx::PgPool;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::{Child, ChildStdout, Command};

#[path = "filament_release/clips.rs"]
mod clips;
mod common;
#[path = "filament_release/storage.rs"]
mod storage;

use common::MachinesDatabase;

fn release_command() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_prism3d"));
    command.env_clear().stdin(Stdio::null()).kill_on_drop(true);
    if let Some(profile) = std::env::var_os("LLVM_PROFILE_FILE") {
        command.env("LLVM_PROFILE_FILE", profile);
    }
    command
}

fn workshop_command(host: &str, filament: Option<&str>, socket: &Path) -> Command {
    let mut command = release_command();
    match filament {
        Some(url) => command.env("PRISM3D_FILAMENT_DATABASE_URL", url),
        None => command.env("FILAMENT_PROFILE", "without_filament"),
    };
    command
        .env("DATABASE_URL", host)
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

async fn wait_for_reverse_reader_failure(stdout: &mut ChildStdout) {
    // This warning is emitted after the reverse reader forgets its revision.
    // A database rollback can come from the independent material catch-up worker
    // before the reverse reader sees the outage. The SSE reads assert recovery.
    let mut lines = BufReader::new(stdout).lines();
    tokio::time::timeout(Duration::from_secs(10), lines.next_line())
        .await
        .expect("wait for the process to observe the failed reverse read")
        .unwrap()
        .expect("Workshop closed its diagnostics before the reverse reader observed the outage");
}

async fn next_invalidation(stream: &mut Response, event: &str, phase: &str) {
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
    .unwrap_or_else(|_| panic!("{phase}: Filament revision did not reach {event}"));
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
    let (host, machines, filament) = tokio::join!(
        test_support::postgres(),
        MachinesDatabase::empty(),
        test_support::postgres()
    );
    let folder = tempfile::tempdir_in(".").unwrap();
    let socket = Path::new(folder.path().file_name().unwrap()).join("workshop.sock");
    let client = Client::builder()
        .no_proxy()
        .unix_socket(socket.clone())
        .build()
        .unwrap();
    let mut command = workshop_command(&host.url, Some(&filament.url), &socket);
    machines.configure(&mut command);
    let mut child = command
        .env(
            "RUST_LOG",
            "off,prism3d::filament_mount::reverse_inventory=warn",
        )
        .stdout(Stdio::piped())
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
    next_invalidation(&mut events, "filament", "first write").await;
    next_invalidation(&mut inventory_events, "printer-slots", "first write").await;
    create_place(&filament.pool, "Other shelf").await;
    next_invalidation(&mut events, "filament", "second write").await;
    next_invalidation(&mut inventory_events, "printer-slots", "second write").await;
    // Observe an unavailable owner, then restore the *same* revision.
    sqlx::query("alter table filament_inventory_history rename to unavailable_history")
        .execute(&filament.pool)
        .await
        .unwrap();
    wait_for_reverse_reader_failure(child.stdout.as_mut().unwrap()).await;
    sqlx::query("alter table unavailable_history rename to filament_inventory_history")
        .execute(&filament.pool)
        .await
        .unwrap();
    next_invalidation(&mut events, "filament", "owner recovery").await;
    next_invalidation(&mut inventory_events, "printer-slots", "owner recovery").await;
    assert!(
        machines_sql!(
            &machines.pool,
            sqlx::query("select id from places"),
            execute
        )
        .is_err(),
        "the live workshop process must not provision the peer table"
    );
    drop(events);
    drop(inventory_events);
    stop(&mut child).await;
    // Restart without deleting the socket or any owner database.
    let mut restarted = command.spawn().unwrap();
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
    let (host, machines, production) = tokio::join!(
        test_support::postgres(),
        MachinesDatabase::empty(),
        test_support::postgres()
    );
    let folder = tempfile::tempdir_in(".").unwrap();
    let socket = Path::new(folder.path().file_name().unwrap()).join("workshop.sock");
    let mut command = workshop_command(&host.url, None, &socket);
    machines.configure(&mut command);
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
async fn only_an_enabled_workshop_mounts_the_sqlite_queue_and_not_the_journal() {
    let (host, machines) = tokio::join!(test_support::postgres(), test_support::postgres());
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("production.sqlite3");
    let client = Client::builder().no_proxy().build().unwrap();
    for (profile, expected) in [
        (None, StatusCode::NOT_FOUND),
        (Some("without_workflow"), StatusCode::NOT_FOUND),
        (Some("with_workflow"), StatusCode::UNAUTHORIZED),
    ] {
        let reserve = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = reserve.local_addr().unwrap();
        drop(reserve);
        let mut command = workshop_command(&host.url, None, Path::new("unused"));
        command
            .env(common::machines::DATABASE_URL, &machines.url)
            .current_dir(folder.path())
            .env_remove("PRISM3D_FILAMENT_PROXY_SOCKET")
            .env("PRISM3D_BIND", addr.to_string())
            .env(
                "PRISM3D_HOST_GRANT_HISTORY",
                uuid::Uuid::from_u128(1).to_string(),
            );
        if let Some(profile) = profile {
            command.env("WORKFLOW_PROFILE", profile);
        }
        let mut child = command.spawn().unwrap();
        wait_ready(&client, &mut child, &format!("http://{addr}/health")).await;
        let queue = client
            .get(format!("http://{addr}/api/production/queue"))
            .send()
            .await
            .unwrap();
        assert_eq!(queue.status(), expected);
        assert_eq!(path.exists(), profile == Some("with_workflow"));
        let journal = client
            .post(format!(
                "http://{addr}/api/production/request-input-preparations"
            ))
            .send()
            .await
            .unwrap();
        assert_eq!(journal.status(), StatusCode::NOT_FOUND);
        stop(&mut child).await;
    }
}

#[tokio::test]
async fn the_workshop_does_not_open_ingress_with_an_unusable_filament_database() {
    let (host, machines, wrong_owner) = tokio::join!(
        test_support::postgres(),
        MachinesDatabase::empty(),
        test_support::host_database()
    );
    let folder = tempfile::tempdir_in(".").unwrap();
    let socket = Path::new(folder.path().file_name().unwrap()).join("workshop.sock");
    let mut command = workshop_command(&host.url, None, &socket);
    machines.configure(&mut command);
    command.env_remove("FILAMENT_PROFILE");
    for database in ["", "not-a-postgres-url", wrong_owner.url.as_str()] {
        let output = tokio::time::timeout(
            Duration::from_secs(15),
            command
                .env("PRISM3D_FILAMENT_DATABASE_URL", database)
                .output(),
        )
        .await
        .expect("an unusable Filament store must not start serving")
        .unwrap();
        assert_eq!(output.status.code(), Some(1));
        assert!(!socket.exists());
    }
    prism3d_host::migrate_postgres(&wrong_owner.pool)
        .await
        .expect("the wrong owner retains a valid Host database");
}

#[tokio::test]
async fn the_workshop_refuses_a_damaged_inventory_catalog_then_serves_with_the_corrected_catalog() {
    let folder = tempfile::tempdir_in(".").unwrap();
    let local = folder.path().canonicalize().unwrap();
    let catalog = local.join("catalog");
    std::fs::create_dir(&catalog).unwrap();
    test_support::pack_catalog(&catalog, b"not a database");
    let socket = Path::new(folder.path().file_name().unwrap()).join("workshop.sock");
    let mut command = workshop_command("", None, &socket);
    command
        .env_remove("DATABASE_URL")
        .env_remove("FILAMENT_PROFILE")
        .env("PRISM3D_HOST_SQLITE_PATH", local.join("host.sqlite3"))
        .env(
            "PRISM3D_MACHINES_SQLITE_PATH",
            local.join("machines.sqlite3"),
        )
        .env(
            "PRISM3D_FILAMENT_SQLITE_PATH",
            local.join("filament.sqlite3"),
        )
        .env("FILAMENT_CATALOG", catalog);
    let refused = tokio::time::timeout(Duration::from_secs(20), command.output())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(refused.status.code(), Some(1));

    let client = Client::builder()
        .no_proxy()
        .unix_socket(socket)
        .build()
        .unwrap();
    let mut started = command
        .env("FILAMENT_CATALOG", test_support::catalog())
        .spawn()
        .unwrap();
    wait_ready(
        &client,
        &mut started,
        "http://localhost/api/filament/health",
    )
    .await;
    stop(&mut started).await;
}

#[tokio::test]
async fn the_workshop_defaults_to_a_persistent_sqlite_filament_owner() {
    let (host, machines) = tokio::join!(test_support::postgres(), MachinesDatabase::empty());
    let folder = tempfile::tempdir_in(".").unwrap();
    let socket = Path::new(folder.path().file_name().unwrap()).join("workshop.sock");
    let sqlite = folder.path().join("inventory.sqlite3");
    let mut command = workshop_command(&host.url, None, &socket);
    machines.configure(&mut command);
    command
        .env_remove("FILAMENT_PROFILE")
        .env("PRISM3D_FILAMENT_SQLITE_PATH", &sqlite);
    let client = Client::builder()
        .no_proxy()
        .unix_socket(socket)
        .build()
        .unwrap();
    let health = "http://localhost/api/filament/health";
    let mut child = command.spawn().unwrap();
    wait_ready(&client, &mut child, health).await;

    let pool = sqlx::sqlite::SqlitePoolOptions::new()
        .connect_with(sqlx::sqlite::SqliteConnectOptions::new().filename(&sqlite))
        .await
        .expect("the shipped process opened the actual owner SQLite file");
    let (version, peers): (String, i64) = sqlx::query_as(
        "select sqlite_version(), (select count(*) from sqlite_schema
         where name in ('profiles', 'printers', 'jobs'))",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(!version.is_empty());
    assert_eq!(peers, 0);
    sqlx::query(
        "insert into places (id, kind, name, column_count, row_count, code)
         values ($1, 'shelf', 'SQLite shelf', 1, 1, 'SHF')",
    )
    .bind(uuid::Uuid::new_v4())
    .execute(&pool)
    .await
    .unwrap();
    pool.close().await;
    stop(&mut child).await;

    let mut restarted = command.spawn().unwrap();
    wait_ready(&client, &mut restarted, health).await;
    let places: serde_json::Value = client
        .get("http://localhost/api/filament/places")
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(places["places"][0]["name"], "SQLite shelf");
    stop(&mut restarted).await;
}

#[tokio::test]
async fn the_workshop_reopens_its_sqlite_host_alongside_a_postgres_filament_owner() {
    let (machines, filament) = tokio::join!(MachinesDatabase::empty(), test_support::postgres());
    let folder = tempfile::tempdir_in(".").unwrap();
    let socket = Path::new(folder.path().file_name().unwrap()).join("workshop.sock");
    let host_path = folder.path().join("host.sqlite3");
    let mut command = workshop_command("", Some(&filament.url), &socket);
    machines.configure(&mut command);
    command
        .env_remove("DATABASE_URL")
        .env("PRISM3D_HOST_SQLITE_PATH", &host_path);
    let client = Client::builder()
        .no_proxy()
        .unix_socket(socket)
        .build()
        .unwrap();
    let health = "http://localhost/health";
    let check = || client.get("http://localhost/api/session/check").send();
    let mut child = command.spawn().unwrap();
    wait_ready(&client, &mut child, health).await;

    let guest = check().await.unwrap();
    assert_eq!(guest.status(), StatusCode::NO_CONTENT);
    assert_eq!(guest.headers()["x-prism3d-role"], "guest");
    let printers: i64 = machines_sql!(
        &machines.pool,
        sqlx::query_scalar("select count(*) from printers"),
        fetch_one
    )
    .unwrap();
    assert_eq!(printers, 0);
    create_place(&filament.pool, "Postgres shelf").await;
    let places: serde_json::Value = client
        .get("http://localhost/api/filament/places")
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(places["places"][0]["name"], "Postgres shelf");

    let pool = sqlx::sqlite::SqlitePoolOptions::new()
        .connect_with(sqlx::sqlite::SqliteConnectOptions::new().filename(&host_path))
        .await
        .expect("the shipped process opened the configured Host SQLite file");
    let changed = sqlx::query("update sign_in_policy set required = true")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(changed.rows_affected(), 1);
    pool.close().await;
    stop(&mut child).await;

    let mut restarted = command.spawn().unwrap();
    wait_ready(&client, &mut restarted, health).await;
    assert_eq!(check().await.unwrap().status(), StatusCode::UNAUTHORIZED);
    stop(&mut restarted).await;
}

#[tokio::test]
async fn the_workshop_reopens_its_default_machines_file_after_process_restart() {
    let folder = tempfile::tempdir().unwrap();
    let reserve = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = reserve.local_addr().unwrap();
    drop(reserve);
    let mut command = standalone_machines_command(folder.path());
    command.env("PRISM3D_BIND", addr.to_string());
    let client = Client::builder().no_proxy().build().unwrap();
    let health = format!("http://{addr}/health");
    let mut first = command.spawn().unwrap();
    wait_ready(&client, &mut first, &health).await;

    let machines = open_existing_sqlite(&folder.path().join(common::machines::SQLITE_FILE)).await;
    let host = open_existing_sqlite(&folder.path().join("host.sqlite3")).await;
    let machines = printer_service::database::Pool::Sqlite(machines);
    let host = printer_service::database::Pool::Sqlite(host);
    assert_eq!(
        common::machines::assert_native_engine(&machines).await,
        printer_service::database::Engine::Sqlite
    );
    assert!(common::machines::has_relation(&host, "profiles").await);
    assert!(!common::machines::has_relation(&host, "printers").await);
    for peer in ["profiles", "spools", "plate_requests"] {
        assert!(!common::machines::has_relation(&machines, peer).await);
    }
    let peer = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", peer.local_addr().unwrap());
    let id = uuid::Uuid::new_v4();
    let stored = machines_sql!(
        &machines,
        sqlx::query(
            "insert into printers (id, name, protocol, address)
             values ($1, 'Fixture printer', 'moonraker', $2)"
        )
        .bind(id)
        .bind(&address),
        execute
    )
    .unwrap();
    assert_eq!(stored, 1);
    machines.sqlite().unwrap().close().await;
    host.sqlite().unwrap().close().await;
    stop(&mut first).await;

    let mut restarted = command.spawn().unwrap();
    wait_ready(&client, &mut restarted, &health).await;
    let printers: serde_json::Value = client
        .get(format!("http://{addr}/api/printers"))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(printers.as_array().unwrap().len(), 1);
    assert_eq!(printers[0]["id"], id.to_string());
    assert_eq!(printers[0]["name"], "Fixture printer");
    stop(&mut restarted).await;
}

#[tokio::test]
async fn an_explicit_invalid_machines_database_url_does_not_fall_back_to_sqlite() {
    for url in [
        "",
        "not-a-postgres-url",
        "postgres://localhost:invalid/machines",
    ] {
        let folder = tempfile::tempdir().unwrap();
        let local = folder.path().join("fallback.sqlite3");
        let refused = tokio::time::timeout(
            Duration::from_secs(10),
            standalone_machines_command(folder.path())
                .env(common::machines::DATABASE_URL, url)
                .env(common::machines::SQLITE_PATH, &local)
                .output(),
        )
        .await
        .expect("an invalid Machines URL must stop startup")
        .unwrap();
        assert_eq!(refused.status.code(), Some(1));
        assert!(!local.exists());
        assert!(!folder.path().join(common::machines::SQLITE_FILE).exists());
    }
}

fn standalone_machines_command(folder: &Path) -> Command {
    let mut command = workshop_command("", None, Path::new(""));
    command
        .current_dir(folder)
        .env_remove("DATABASE_URL")
        .env_remove("PRISM3D_FILAMENT_PROXY_SOCKET");
    command
}

async fn open_existing_sqlite(path: &Path) -> sqlx::SqlitePool {
    sqlx::SqlitePool::connect_with(sqlx::sqlite::SqliteConnectOptions::new().filename(path))
        .await
        .expect("the shipped process opened the SQLite file")
}
