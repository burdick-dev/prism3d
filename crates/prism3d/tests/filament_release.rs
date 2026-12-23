//! Start the shipped workshop binary over two disposable owner stores.

#![cfg(unix)]

use std::{path::Path, process::Stdio, time::Duration};

use reqwest::{Client, Response, StatusCode};
use sqlx::PgPool;
use tokio::process::{Child, Command};

fn workshop_command(workshop: &str, filament: &str, socket: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_prism3d"));
    command
        .env_clear()
        .env("DATABASE_URL", workshop)
        .env("PRISM3D_FILAMENT_DATABASE_URL", filament)
        .env("PRISM3D_FILAMENT_PROXY_SOCKET", socket)
        .env("PRISM3D_BIND", "127.0.0.1:0")
        .env("PRISM3D_PUBLIC_URL", "http://localhost:8080")
        .env(
            "PRISM3D_SESSION_KEY",
            base64::Engine::encode(&base64::engine::general_purpose::STANDARD, [81_u8; 32]),
        )
        .env("FILAMENT_CATALOG", test_support::catalog())
        .stdin(Stdio::null())
        .kill_on_drop(true);
    if let Some(profile) = std::env::var_os("LLVM_PROFILE_FILE") {
        command.env("LLVM_PROFILE_FILE", profile);
    }
    command
}

async fn wait_ready(client: &Client, child: &mut Child) {
    tokio::time::timeout(Duration::from_secs(20), async {
        while !ready(client).await {
            assert_eq!(
                child.try_wait().unwrap(),
                None,
                "workshop exited during startup"
            );
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("workshop did not open its private proxy socket");
}

async fn ready(client: &Client) -> bool {
    client
        .get("http://localhost/api/filament/health")
        .send()
        .await
        .is_ok_and(|r| r.status() == StatusCode::OK)
}

async fn next_reset(stream: &mut Response) {
    tokio::time::timeout(Duration::from_secs(12), async {
        let mut chunks = Vec::new();
        loop {
            let chunk = stream
                .chunk()
                .await
                .unwrap()
                .expect("Machines stream closed");
            chunks.extend_from_slice(&chunk);
            if chunks
                .windows(b"event: reset".len())
                .any(|line| line == b"event: reset")
            {
                return;
            }
        }
    })
    .await
    .expect("Filament's committed revision did not reach Machines");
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
    wait_ready(&client, &mut child).await;

    let mut events = client
        .get("http://localhost/api/printers/events")
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    // The first reset may be startup; the second one requires a new revision
    // even though nothing in the workshop database is written.
    create_place(&filament.pool, "Fixture shelf").await;
    next_reset(&mut events).await;
    create_place(&filament.pool, "Other shelf").await;
    next_reset(&mut events).await;
    assert!(
        sqlx::query("select id from places")
            .execute(&workshop.pool)
            .await
            .is_err(),
        "the live workshop process must not provision the peer table"
    );
    drop(events);
    stop(&mut child).await;
    // Restart without deleting the socket or either database.
    let mut restarted = workshop_command(&workshop.url, &filament.url, &socket)
        .spawn()
        .unwrap();
    wait_ready(&client, &mut restarted).await;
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
