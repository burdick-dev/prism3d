//! The standalone binary serves sign-in and inventory without a PostgreSQL service.

use std::io;
use std::path::Path;
use std::process::{Output, Stdio};
use std::time::Duration;

use base64::{Engine, engine::general_purpose::STANDARD};
use filament_service::StartError;
use reqwest::{Client, StatusCode, header, redirect::Policy};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader, Lines};
use tokio::net::TcpListener;
use tokio::process::{Child, ChildStdout, Command};
use tokio::task::JoinHandle;
use tokio::time::{sleep, timeout};

use super::standalone::{join, provider_file, provider_routes};
use crate::support::BASIC_RED;

// Give a cold binary time to run both sets of migrations, but bound every wait.
const STARTUP: Duration = Duration::from_secs(20);
const REQUEST: Duration = Duration::from_secs(5);
const HEALTH_POLL: Duration = Duration::from_millis(25);
const INVENTORY: &str = "inventory.sqlite3";
const HOST: &str = "host.sqlite3";

fn command(directory: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_filament-service"));
    command
        .current_dir(directory)
        .env_clear()
        .env("FILAMENT_MODE", "standalone")
        .env("RUST_LOG", "warn")
        .kill_on_drop(true);
    if let Some(profile) = std::env::var_os("LLVM_PROFILE_FILE") {
        command.env("LLVM_PROFILE_FILE", profile);
    }
    command
}

fn browser() -> Client {
    Client::builder()
        .no_proxy()
        .redirect(Policy::none())
        .timeout(REQUEST)
        .build()
        .unwrap()
}

async fn permissions(directory: &Path, host: Option<&str>) -> Output {
    let mut command = command(directory);
    if let Some(host) = host {
        command.env("PRISM3D_HOST_SQLITE_PATH", host);
    }
    timeout(STARTUP, command.args(["permissions", "list"]).output())
        .await
        .expect("permissions command exits")
        .expect("run permissions command")
}

struct Issuer(JoinHandle<io::Result<()>>);

impl Drop for Issuer {
    fn drop(&mut self) {
        self.0.abort();
    }
}

async fn local_issuer(directory: &Path) -> Issuer {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    tokio::fs::write(
        directory.join("providers.toml"),
        provider_file(listener.local_addr().unwrap()),
    )
    .await
    .unwrap();
    Issuer(tokio::spawn(async move {
        axum::serve(listener, provider_routes()).await
    }))
}

struct Running {
    child: Child,
    log: Lines<BufReader<ChildStdout>>,
}

impl Running {
    async fn start(directory: &Path, bind: &str, base: &str, client: &Client) -> Self {
        // No PostgreSQL URL or inherited deployment settings for either owner.
        let mut child = command(directory)
            .env("FILAMENT_BIND", bind)
            .env("PRISM3D_PUBLIC_URL", base)
            .env("PRISM3D_SESSION_KEY", STANDARD.encode([42; 32]))
            .env("PRISM3D_PROVIDERS_FILE", "providers.toml")
            .env("LOCAL_SECRET", "fixture")
            .env("PRISM3D_FILAMENT_SQLITE_PATH", INVENTORY)
            .env("FILAMENT_CATALOG", directory.join("catalog"))
            .env("FILAMENT_WEB_ROOT", directory)
            .env("TAILSCALE_API_URL", base)
            .stdout(Stdio::piped())
            .spawn()
            .expect("start standalone Filament");
        let log = BufReader::new(child.stdout.take().unwrap()).lines();
        let mut release = Self { child, log };
        timeout(STARTUP, release.wait_until_ready(base, client))
            .await
            .expect("standalone Filament starts");
        release
    }

    async fn wait_until_ready(&mut self, base: &str, client: &Client) {
        let health = format!("{base}/api/filament/health");
        loop {
            self.assert_running().await;
            match client.get(&health).send().await {
                Ok(response) => {
                    assert_eq!(response.status(), StatusCode::OK);
                    return;
                }
                Err(_) => sleep(HEALTH_POLL).await,
            }
        }
    }

    async fn assert_running(&mut self) {
        let Some(exit) = self.child.try_wait().unwrap() else {
            return;
        };
        let mut log = Vec::new();
        while let Some(line) = self.log.next_line().await.unwrap() {
            log.push(line);
        }
        panic!(
            "Filament exited {exit} before listening:\n{}",
            log.join("\n")
        );
    }

    async fn setup_code(&mut self) -> String {
        timeout(REQUEST, self.read_setup_code())
            .await
            .expect("initial setup code")
    }

    async fn read_setup_code(&mut self) -> String {
        // The operator gets the one-time enrollment code from the release's log.
        while let Some(line) = self.log.next_line().await.unwrap() {
            let Some((_, code)) = line.split_once("Setup code: ") else {
                continue;
            };
            return code.trim().to_owned();
        }
        panic!("Filament stopped before giving the initial setup code");
    }

    async fn stop(mut self) {
        timeout(REQUEST, self.child.kill())
            .await
            .expect("stop the Filament process")
            .expect("reap the Filament process");
    }
}

async fn save_spool(client: &Client, base: &str, session: &str) -> String {
    let policy = client
        .post(format!("{base}/api/sign-in-policy"))
        .header(header::COOKIE, session)
        .json(&json!({"required": true}))
        .send()
        .await
        .unwrap();
    assert_eq!(policy.status(), StatusCode::NO_CONTENT);
    let created = client
        .post(format!("{base}/api/filament/spools"))
        .header(header::COOKIE, session)
        .json(&json!({
            "color_id": BASIC_RED,
            "starting_weight_grams": 750,
            "bought_as": "refill",
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(created.status(), StatusCode::CREATED);
    let spool: Value = created.json().await.unwrap();
    spool["spools"][0]["code"].as_str().unwrap().to_owned()
}

async fn assert_sqlite(path: &Path) {
    let mut file = tokio::fs::File::open(path).await.unwrap();
    let mut signature = [0; 16];
    file.read_exact(&mut signature).await.unwrap();
    assert_eq!(&signature, b"SQLite format 3\0", "{path:?}");
}

async fn installation(directory: &Path) -> (Issuer, String, String) {
    let catalog = directory.join("catalog");
    tokio::task::spawn_blocking(move || {
        test_support::write_catalog(
            &catalog,
            test_support::CATALOG_SCHEMA,
            test_support::CATALOG_ROWS,
        );
    })
    .await
    .unwrap();
    let issuer = local_issuer(directory).await;
    tokio::fs::write(directory.join("standalone.html"), super::web::INDEX)
        .await
        .unwrap();
    let reserved = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = reserved.local_addr().unwrap();
    // Passkeys are available at localhost, so this origin can require sign-in.
    let base = format!("http://localhost:{}", address.port());
    let bind = address.to_string();
    (issuer, bind, base)
}

#[tokio::test]
async fn sqlite_release_preserves_sign_in_and_inventory_across_process_restart() {
    let directory = tempfile::tempdir().unwrap();
    let directory = directory.path();
    let (_issuer, bind, base) = installation(directory).await;
    let client = browser();
    let mut first = Running::start(directory, &bind, &base, &client).await;
    let session = join(&client, &base, &first.setup_code().await).await;
    let code = save_spool(&client, &base, &session).await;
    first.stop().await;

    // Keep the session, but not the stopped process's HTTP connections.
    let client = browser();
    let restarted = Running::start(directory, &bind, &base, &client).await;
    let spool = format!("{base}/api/filament/spools/{code}");
    let signed_out = client.get(&spool).send().await.unwrap();
    assert_eq!(signed_out.status(), StatusCode::UNAUTHORIZED);
    let signed_in = client
        .get(&spool)
        .header(header::COOKIE, session)
        .send()
        .await
        .unwrap();
    assert_eq!(signed_in.status(), StatusCode::OK);
    let stored: Value = signed_in.json().await.unwrap();
    assert_eq!(stored["code"], code);
    assert_eq!(stored["starting_grams"], 750.0);
    assert_eq!(stored["remaining_grams"], 750.0);
    restarted.stop().await;
    assert_sqlite(&directory.join(HOST)).await;
    assert_sqlite(&directory.join(INVENTORY)).await;

    let list = permissions(directory, None).await;
    assert_eq!(
        list.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&list.stdout)
    );
    let roster: Vec<Value> = serde_json::from_slice(&list.stdout).unwrap();
    assert_eq!(roster.len(), 1);
    assert_eq!(roster[0]["name"], "Ada");
    assert_eq!(roster[0]["workshop_role"], "admin");
    assert_eq!(
        permissions(directory, Some(INVENTORY)).await.status.code(),
        Some(1)
    );
}

async fn storage_overview(client: &Client, url: &str, session: &str) -> Value {
    client
        .get(url)
        .header(header::COOKIE, session)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap()
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[tokio::test]
async fn storage_preserves_quota_across_restart_and_never_recreates_a_lost_root() {
    use std::os::unix::fs::MetadataExt;

    let disk = tempfile::tempdir().unwrap();
    let directory = disk.path();
    let (_issuer, bind, base) = installation(directory).await;
    let client = browser();
    let mut first = Running::start(directory, &bind, &base, &client).await;
    let url = format!("{base}/api/storage/admin");
    for request in [client.get(&url), client.put(&url)] {
        let response = request
            .header("x-prism3d-role", "admin")
            .header("x-prism3d-profile", uuid::Uuid::from_u128(1).to_string())
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), 401);
        assert_eq!(
            response.headers()[header::CACHE_CONTROL],
            "private, no-store"
        );
    }
    let session = join(&client, &base, &first.setup_code().await).await;
    let overview = storage_overview(&client, &url, &session).await;
    assert_eq!(overview["roots"], json!([]));
    assert_eq!(overview["can_add_s3"], false);
    assert!(overview.get("projects").is_none());
    let local = &overview["locations"][0];
    assert_eq!(local["health"], "available");
    let edit =
        json!({"action":"quota","id":local["id"],"revision":local["revision"],"bytes":"8192"});
    let save = client
        .put(&url)
        .header(header::COOKIE, &session)
        .json(&edit)
        .send()
        .await
        .unwrap();
    assert_eq!(save.status(), 204);
    assert_eq!(save.content_length(), Some(0));
    first.stop().await;

    let storage = directory.join("prism3d-storage");
    assert_eq!(
        tokio::fs::metadata(&storage).await.unwrap().mode() & 0o777,
        0o700
    );
    assert_sqlite(&storage.join("catalog.sqlite3")).await;
    let root = storage.join("local");
    let offline = storage.join("offline");
    tokio::fs::rename(&root, &offline).await.unwrap();
    let client = browser();
    let restarted = Running::start(directory, &bind, &base, &client).await;
    let missing = storage_overview(&client, &url, &session).await;
    assert_eq!(missing["locations"][0]["health"], "unavailable");
    assert_eq!(missing["locations"][0]["capacity"], Value::Null);
    assert!(!root.exists());
    tokio::fs::rename(&offline, &root).await.unwrap();
    let restored = storage_overview(&client, &url, &session).await;
    let saved = &restored["locations"][0];
    assert_eq!(saved["id"], local["id"]);
    assert_eq!(saved["health"], "available");
    assert_eq!(saved["capacity"]["admin_quota_bytes"], "8192");
    restarted.stop().await;
}

#[tokio::test]
async fn sqlite_permissions_does_not_create_a_missing_host_file() {
    let directory = tempfile::tempdir().unwrap();
    assert_eq!(
        permissions(directory.path(), None).await.status.code(),
        Some(1)
    );
    assert!(!directory.path().join(HOST).exists());
}

#[tokio::test]
async fn a_bad_host_postgres_opt_in_exits_before_opening_either_sqlite_file() {
    let directory = tempfile::tempdir().unwrap();
    let output = timeout(
        STARTUP,
        command(directory.path())
            .env("DATABASE_URL", "sqlite:wrong-engine.sqlite3")
            .env("PRISM3D_PUBLIC_URL", "http://localhost")
            .env("PRISM3D_SESSION_KEY", STANDARD.encode([42; 32]))
            .env("PRISM3D_FILAMENT_SQLITE_PATH", INVENTORY)
            .output(),
    )
    .await
    .expect("the process rejects the Host connection")
    .expect("start the process");
    assert_eq!(output.status.code(), Some(1));
    assert!(!directory.path().join(HOST).exists());
    assert!(!directory.path().join(INVENTORY).exists());
}

#[tokio::test]
async fn standalone_refuses_sqlite_path_aliases_before_creating_an_owner_file() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("shared.sqlite3");
    let alias = directory.path().join("child/../shared.sqlite3");
    tokio::fs::create_dir(directory.path().join("child"))
        .await
        .unwrap();
    assert_shared_paths_refused(&path, &alias).await;
    assert!(!path.exists());
}

async fn assert_shared_paths_refused(path: &Path, alias: &Path) {
    let refused = filament_service::run(|name| match name {
        "FILAMENT_MODE" => Some("standalone".into()),
        "PRISM3D_PUBLIC_URL" => Some("http://localhost".into()),
        "PRISM3D_SESSION_KEY" => Some(STANDARD.encode([42; 32])),
        "PRISM3D_HOST_SQLITE_PATH" => Some(path.to_str().unwrap().into()),
        "PRISM3D_FILAMENT_SQLITE_PATH" => Some(alias.to_str().unwrap().into()),
        _ => None,
    })
    .await;
    assert!(matches!(refused, Err(StartError::SharedDatabase)));
}

#[cfg(unix)]
#[tokio::test]
async fn standalone_refuses_shared_sqlite_inodes_before_migrating() {
    let directory = tempfile::tempdir().unwrap();
    let host = directory.path().join("host.sqlite3");
    let inventory = directory.path().join("inventory.sqlite3");
    tokio::fs::File::create(&host).await.unwrap();
    tokio::fs::hard_link(&host, &inventory).await.unwrap();
    assert_shared_paths_refused(&host, &inventory).await;
    assert_eq!(tokio::fs::metadata(host).await.unwrap().len(), 0);
}

#[tokio::test]
async fn separate_sqlite_paths_may_be_selected_before_the_files_exist() {
    use prism3d_host::HostDatabaseConfig;

    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("private-host.sqlite3");
    let host = HostDatabaseConfig::from_lookup(|name| {
        (name == "PRISM3D_HOST_SQLITE_PATH").then(|| path.to_string_lossy().into_owned())
    })
    .unwrap();
    let inventory = uuid::Uuid::new_v4().to_string();
    let config = filament_service::DatabaseConfig::Sqlite(inventory.clone().into());
    filament_service::check_host_database(&host, &config)
        .await
        .expect("an independent relative path is allowed");
    assert!(!path.exists());
    assert!(!Path::new(&inventory).exists());
}
