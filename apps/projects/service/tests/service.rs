//! Startup against a disposable owner database without other Prism3D services.

use std::net::SocketAddr;
use std::process::Stdio;
use std::time::Duration;

use project_service::{Config, Database, Engine, Pool, StartError, start_database};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::{Child, Command};
use tokio::time::{Instant, timeout, timeout_at};

#[macro_use]
#[path = "support/database.rs"]
mod database;
#[path = "service/owner_database.rs"]
mod owner_database;

use database::{OwnerDatabase, selected_engine};

#[tokio::test]
async fn the_binary_rejects_bad_deployment_settings() {
    let db = BinaryDatabase::fresh().await;
    let storage = storage_data();
    for (setting, value) in [
        ("PROJECT_BIND", Some("not an address")),
        ("DATABASE_URL", Some("not a database url")),
        ("DATABASE_URL", Some("")),
        ("PRISM3D_STORAGE_DATABASE_URL", Some("")),
        ("PROJECT_STORAGE_DATA_DIR", None),
    ] {
        let mut command = service_command(&db, storage.path());
        if let Some(value) = value {
            command.env(setting, value);
        } else {
            command.env_remove(setting);
        }
        assert_startup_refused(command, &format!("{setting}={value:?}")).await;
    }
    assert!(!db.has_migration_history(storage.path()).await);
    assert!(!storage.path().join("projects.sqlite3").exists());

    // Each refusal changes just one setting from this working deployment.
    let mut service = service_command(&db, storage.path())
        .spawn()
        .expect("start project-service");
    check_health(&mut service).await;
    service.kill().await.expect("stop project-service");
}

#[cfg(unix)]
#[tokio::test]
async fn the_binary_refuses_a_non_utf8_postgres_opt_in_without_opening_either_file() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;

    let storage = storage_data();
    for setting in ["DATABASE_URL", "PRISM3D_STORAGE_DATABASE_URL"] {
        let mut command = service_command(&BinaryDatabase::Sqlite, storage.path());
        command.env(setting, OsStr::from_bytes(b"postgres://\xff"));
        assert_startup_refused(command, setting).await;
    }
    assert!(!storage.path().join("projects.sqlite3").exists());
    assert!(!storage.path().join("catalog.sqlite3").exists());
}

#[tokio::test]
async fn the_binary_refuses_a_damaged_projects_file_without_replacing_it() {
    let storage = storage_data();
    let file = storage.path().join("projects.sqlite3");
    let saved = b"damaged Projects data";
    tokio::fs::write(&file, saved).await.unwrap();
    let command = service_command(&BinaryDatabase::Sqlite, storage.path());
    assert_startup_refused(command, "damaged Projects database").await;
    assert_eq!(tokio::fs::read(file).await.unwrap(), saved);
    let catalog = tokio::fs::metadata(storage.path().join("catalog.sqlite3"))
        .await
        .unwrap();
    assert!(catalog.is_file());
}

#[cfg(unix)]
#[tokio::test]
async fn private_staging_reopens_only_a_stale_socket_in_a_private_directory() {
    use std::io::ErrorKind;
    use std::os::unix::fs::PermissionsExt;
    use tokio::fs;
    let db = OwnerDatabase::fresh().await;
    let private = || async {
        start_database(
            &db.database,
            "127.0.0.1:0".parse().unwrap(),
            Config::default(),
        )
        .await
        .unwrap()
        .2
    };
    let dir = tempfile::Builder::new().prefix("").tempdir().unwrap();
    let path = dir.path().join("staging.sock");
    fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o755))
        .await
        .unwrap();
    let error = private()
        .await
        .bind(dir.path())
        .await
        .expect_err("staging needs a private directory");
    assert_eq!(error.kind(), ErrorKind::PermissionDenied);
    fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o700))
        .await
        .unwrap();
    let listener = private().await.bind(dir.path()).await.unwrap();
    assert!(private().await.bind(dir.path()).await.is_err());
    drop(listener);
    drop(private().await.bind(dir.path()).await.unwrap());
    fs::remove_file(&path).await.unwrap();
    fs::write(&path, b"keep").await.unwrap();
    assert!(private().await.bind(dir.path()).await.is_err());
    assert_eq!(fs::read(path).await.unwrap(), b"keep");
}

#[cfg(unix)]
#[tokio::test]
async fn the_binary_refuses_to_serve_when_staging_is_not_private() {
    use std::io::ErrorKind;
    use std::os::unix::fs::PermissionsExt;
    use tokio::fs;

    let db = BinaryDatabase::fresh().await;
    let dir = tempfile::Builder::new().prefix("").tempdir().unwrap();
    let storage = storage_data();
    let mut command = service_command(&db, storage.path());
    command.env("PROJECT_STAGING_DIR", dir.path());
    fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o755))
        .await
        .unwrap();
    // The bind test above checks the typed permission error; this one checks process refusal.
    assert_startup_refused(command, "non-private staging directory").await;
    assert!(
        db.has_migration_history(storage.path()).await,
        "startup must get past the database before refusing the staging directory"
    );
    let error = fs::symlink_metadata(dir.path().join("staging.sock"))
        .await
        .expect_err("refused startup must not leave a staging socket");
    assert_eq!(error.kind(), ErrorKind::NotFound);
}

fn storage_data() -> tempfile::TempDir {
    let storage = tempfile::tempdir().unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(storage.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
    }
    std::fs::create_dir(storage.path().join("library")).unwrap();
    std::fs::create_dir(storage.path().join("scratch")).unwrap();
    storage
}

enum BinaryDatabase {
    Postgres(test_support::Postgres),
    Sqlite,
}

impl BinaryDatabase {
    async fn fresh() -> Self {
        match selected_engine() {
            Engine::Postgres => Self::Postgres(test_support::postgres().await),
            Engine::Sqlite => Self::Sqlite,
        }
    }

    async fn has_migration_history(&self, storage: &std::path::Path) -> bool {
        let Some(pool) = self.open_existing(storage).await else {
            return false;
        };
        owner_database::table_exists(&pool, "_sqlx_migrations").await
    }

    async fn open_existing(&self, storage: &std::path::Path) -> Option<Pool> {
        Some(match self {
            Self::Postgres(db) => Pool::from(db.pool.clone()),
            Self::Sqlite => {
                let path = storage.join("projects.sqlite3");
                if !path.exists() {
                    return None;
                }
                open_sqlite(&path).await.into()
            }
        })
    }
}

async fn open_sqlite(path: &std::path::Path) -> sqlx::SqlitePool {
    let options = sqlx::sqlite::SqliteConnectOptions::new().filename(path);
    sqlx::sqlite::SqlitePoolOptions::new()
        .connect_with(options)
        .await
        .unwrap()
}

fn service_command(database: &BinaryDatabase, storage_data: &std::path::Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_project-service"));
    command.env_clear();
    if let Some(profile) = std::env::var_os("LLVM_PROFILE_FILE") {
        command.env("LLVM_PROFILE_FILE", profile);
    }
    if let BinaryDatabase::Postgres(db) = database {
        command.env("DATABASE_URL", &db.url);
    }
    command
        // Inherit no deployment state, but give the child writable private
        // scratch space for multipart uploads on sandboxed test hosts.
        .env("TMPDIR", storage_data.join("scratch"))
        .env(
            "PROJECT_STORAGE_DATA_DIR",
            storage_data.canonicalize().unwrap(),
        )
        .env("PROJECT_BIND", "127.0.0.1:0")
        .env("RUST_LOG", "project_service=info")
        .env("NO_COLOR", "1")
        .stdout(Stdio::piped())
        .kill_on_drop(true);
    command
}

async fn assert_startup_refused(mut command: Command, case: &str) {
    let output = timeout(Duration::from_secs(10), command.output())
        .await
        .unwrap_or_else(|_| panic!("project-service should exit for {case}"))
        .expect("run project-service");
    assert_eq!(
        output.status.code(),
        Some(1),
        "startup should refuse {case}: {}",
        String::from_utf8_lossy(&output.stdout)
    );
}

#[cfg(unix)]
async fn check_private_listener(directory: &std::path::Path) {
    let private = reqwest::Client::builder()
        .timeout(Duration::from_secs(5))
        .unix_socket(directory.join("staging.sock"))
        .build()
        .unwrap();
    assert_eq!(
        private
            .post("http://localhost/gcode/prepare")
            .send()
            .await
            .unwrap()
            .status(),
        401
    );
}

#[cfg(unix)]
#[tokio::test]
async fn the_binary_answers_health_and_exits_cleanly_on_sigterm() {
    use std::os::unix::fs::PermissionsExt;

    let db = BinaryDatabase::fresh().await;
    let directory = tempfile::Builder::new().prefix("").tempdir().unwrap();
    tokio::fs::set_permissions(directory.path(), std::fs::Permissions::from_mode(0o700))
        .await
        .unwrap();
    let storage = storage_data();
    let mut service = service_command(&db, storage.path())
        // The default logging configuration must still announce readiness.
        .env_remove("RUST_LOG")
        .env("PROJECT_STAGING_DIR", directory.path())
        .spawn()
        .expect("start project-service");
    check_health(&mut service).await;
    check_private_listener(directory.path()).await;
    stop(&mut service).await;
}

#[cfg(unix)]
#[tokio::test]
async fn the_binary_restarts_with_its_private_receipt_and_independent_storage_catalog() {
    let db = BinaryDatabase::fresh().await;
    let storage = storage_data();
    let client = local_client();
    let owner = uuid::Uuid::new_v4().to_string();
    let mut service = service_command(&db, storage.path()).spawn().unwrap();
    let address = check_health(&mut service).await;
    let location = deployed_location(&client, address, &owner).await;
    let artifact = upload_original(&client, address, &owner, &location).await;
    stop(&mut service).await;

    let pool = db.open_existing(storage.path()).await.unwrap();
    let history = owner_database::migration_history(&pool).await;
    assert_eq!(history.len(), 3);
    assert!(owner_database::table_exists(&pool, "project_artifacts").await);
    assert!(!owner_database::table_exists(&pool, "storage_writes").await);
    let catalog: Pool = open_sqlite(&storage.path().join("catalog.sqlite3"))
        .await
        .into();
    assert!(!owner_database::table_exists(&catalog, "project_artifacts").await);
    let stored_location: uuid::Uuid = owner_sql!(
        &catalog,
        sqlx::query_scalar("select location_id from storage_writes",),
        fetch_one
    )
    .unwrap();
    assert_eq!(stored_location.to_string(), location);
    assert_eq!(
        storage.path().join("projects.sqlite3").exists(),
        pool.sqlite().is_some()
    );
    // These are inspection connections, not a second owner. Release SQLite
    // readers before the restarted process opens and migrates its files.
    catalog.sqlite().unwrap().close().await;
    if let Some(local) = pool.sqlite() {
        local.close().await;
    }

    let mut service = service_command(&db, storage.path()).spawn().unwrap();
    let address = check_health(&mut service).await;
    assert_original(&client, address, &owner, &artifact).await;
    stop(&mut service).await;
    let pool = db.open_existing(storage.path()).await.unwrap();
    assert_eq!(owner_database::migration_history(&pool).await, history);
}

#[cfg(unix)]
async fn deployed_location(client: &reqwest::Client, address: SocketAddr, owner: &str) -> String {
    let response = client
        .get(format!(
            "http://{address}/api/projects/storage/destinations"
        ))
        .header("X-Prism3D-Profile", owner)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 200);
    let response: serde_json::Value = response.json().await.unwrap();
    assert_eq!(response["locations"][0]["is_default"], true);
    response["locations"][0]["id"].as_str().unwrap().to_owned()
}

#[cfg(unix)]
const ORIGINAL: &[u8] = b"; generated by PrusaSlicer 2.9.1\r\nG28\r\nG1 X3.5 Y10 E0.05 F800\r\n";

#[cfg(unix)]
async fn upload_original(
    client: &reqwest::Client,
    address: SocketAddr,
    owner: &str,
    location: &str,
) -> String {
    use reqwest::multipart::{Form, Part};
    let upload = Form::new()
        .text("upload_id", uuid::Uuid::new_v4().to_string())
        .text("location_id", location.to_owned())
        .part("file", Part::bytes(ORIGINAL).file_name("probe.gcode"));
    let response = client
        .post(format!("http://{address}/api/projects/artifacts"))
        .header("X-Prism3D-Profile", owner)
        .header("X-Prism3D-Import-Scope", owner)
        .header("X-Prism3D-Upload", "1")
        .multipart(upload)
        .send()
        .await
        .unwrap();
    let status = response.status();
    let receipt: serde_json::Value = response.json().await.unwrap();
    assert_eq!(status, 201, "{receipt}");
    assert_eq!(receipt["location_id"], location);
    receipt["id"].as_str().unwrap().to_owned()
}

#[cfg(unix)]
async fn assert_original(
    client: &reqwest::Client,
    address: SocketAddr,
    owner: &str,
    artifact: &str,
) {
    let url = format!("http://{address}/api/projects/artifacts/{artifact}/original");
    let response = client
        .get(&url)
        .header("X-Prism3D-Profile", owner)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 200);
    assert_eq!(response.headers()["cache-control"], "private, no-store");
    assert_eq!(response.bytes().await.unwrap(), ORIGINAL);
    let response = client
        .get(&url)
        .header("X-Prism3D-Profile", uuid::Uuid::new_v4().to_string())
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 404);
}

#[cfg(unix)]
#[tokio::test]
async fn the_binary_serves_without_staging_when_the_directory_is_empty() {
    let db = BinaryDatabase::fresh().await;
    let directory = tempfile::tempdir().unwrap();
    let storage = storage_data();
    let mut service = service_command(&db, storage.path())
        .current_dir(directory.path())
        .env("PROJECT_STAGING_DIR", "")
        .spawn()
        .expect("start project-service");
    check_health(&mut service).await;
    assert!(!directory.path().join("staging.sock").exists());
    stop(&mut service).await;
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[tokio::test]
async fn a_contended_storage_directory_is_not_reused_by_another_projects_process() {
    let storage = storage_data();
    let path = storage.path().canonicalize().unwrap();
    let held = prism3d_storage::directory(&path).unwrap();
    held.try_lock().unwrap();
    let db = BinaryDatabase::fresh().await;
    assert_startup_refused(
        service_command(&db, storage.path()),
        "contended Storage directory",
    )
    .await;
    assert!(!path.join("catalog.sqlite3").exists());
    assert!(!db.has_migration_history(storage.path()).await);
}

async fn ready_address(service: &mut Child) -> SocketAddr {
    let mut output = BufReader::new(service.stdout.as_mut().expect("stdout")).lines();
    let ready_by = Instant::now() + Duration::from_secs(10);
    let mut startup = Vec::new();
    loop {
        let line = match timeout_at(ready_by, output.next_line()).await {
            Ok(Ok(Some(line))) => line,
            stopped => panic!(
                "project-service did not announce a listener ({stopped:?}):\n{}",
                startup.join("\n")
            ),
        };
        if let Some((_, address)) = line.split_once("address=Ok(") {
            return address
                .trim_end_matches(')')
                .parse()
                .expect("bound address");
        }
        startup.push(line);
    }
}

fn local_client() -> reqwest::Client {
    reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(5))
        .build()
        .expect("client")
}

async fn check_health(service: &mut Child) -> SocketAddr {
    let address = ready_address(service).await;
    let response = local_client()
        .get(format!("http://{address}/health"))
        .send()
        .await
        .expect("health request");
    assert_eq!(response.status(), 200);
    assert_eq!(response.text().await.expect("health body"), "ok");
    address
}

#[cfg(unix)]
async fn stop(service: &mut Child) {
    let pid = service.id().expect("project-service PID").to_string();
    let sent = Command::new("kill")
        .args(["-TERM", &pid])
        .status()
        .await
        .expect("send SIGTERM");
    assert!(sent.success(), "could not signal project-service: {sent}");
    let status = timeout(Duration::from_secs(5), service.wait())
        .await
        .expect("project-service should shut down")
        .expect("wait for project-service");
    assert!(
        status.success(),
        "project-service did not exit cleanly: {status}"
    );
}

#[tokio::test]
async fn projects_health_requires_exactly_one_trusted_profile() {
    let db = OwnerDatabase::fresh().await;
    let bind = "127.0.0.1:0".parse().expect("bind");
    let (listener, router, _) = start_database(&db.database, bind, Config::default())
        .await
        .expect("start");
    let addr = listener.local_addr().expect("address");
    let server = tokio::spawn(async move { axum::serve(listener, router).await });
    let client = reqwest::Client::new();
    let health = client
        .get(format!("http://{addr}/health"))
        .send()
        .await
        .expect("health");
    assert_eq!(health.status(), 200);
    assert_eq!(health.text().await.expect("body"), "ok");

    let url = format!("http://{addr}/api/projects/health");
    let anonymous = client.get(&url).send().await.expect("anonymous request");
    assert_eq!(anonymous.status(), 401);
    let malformed = client
        .get(&url)
        .header("X-Prism3D-Profile", "not-a-profile")
        .send()
        .await
        .expect("malformed profile");
    assert_eq!(malformed.status(), 401);
    let duplicate = client
        .get(&url)
        .header("X-Prism3D-Profile", "d4464fe5-f670-41c5-a3a0-becd71e938ff")
        .header("X-Prism3D-Profile", "2abb7249-545c-4439-ac38-707b6a932f1c")
        .send()
        .await
        .expect("duplicate profile");
    assert_eq!(duplicate.status(), 401);
    let signed_in = client
        .get(&url)
        .header("X-Prism3D-Profile", "d4464fe5-f670-41c5-a3a0-becd71e938ff")
        .send()
        .await
        .expect("proxied request");
    assert_eq!(signed_in.status(), 200);
    server.abort();
}

#[tokio::test]
async fn startup_reports_connection_and_bind_failures() {
    let bind = "127.0.0.1:0".parse().expect("bind");
    let error = project_service::start("not a database url", bind)
        .await
        .expect_err("invalid database URL");
    assert!(matches!(error, StartError::Connect(_)), "{error}");

    let db = OwnerDatabase::fresh().await;
    let taken = tokio::net::TcpListener::bind(bind).await.expect("bind");
    let error = start_database(
        &db.database,
        taken.local_addr().expect("address"),
        Config::default(),
    )
    .await
    .err()
    .expect("port taken");
    assert!(matches!(error, StartError::Bind(_)), "{error}");
    if let Database::Postgres(url) = &db.database {
        // Existing embedders opt in through this entry point.
        let (listener, _) = project_service::start(url, bind).await.unwrap();
        assert!(listener.local_addr().unwrap().ip().is_loopback());
    }
}

#[tokio::test]
async fn serves_the_projects_shell_and_assets_without_falling_back_for_unknown_paths() {
    let db = OwnerDatabase::fresh().await;
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/web");
    let config =
        Config::from_lookup(|key| (key == "PROJECT_WEB_ROOT").then(|| root.into())).unwrap();
    let (listener, router, _) =
        start_database(&db.database, "127.0.0.1:0".parse().unwrap(), config)
            .await
            .unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, router).await });
    let client = reqwest::Client::new();
    let get = |path| client.get(format!("http://{address}{path}")).send();
    let index = include_str!("fixtures/web/index.html");
    let script = include_str!("fixtures/web/assets/test.js");
    for path in [
        "/projects",
        "/projects/",
        "/projects/discover",
        "/projects/library",
        "/projects/library/import",
        "/projects/library/d4464fe5-f670-41c5-a3a0-becd71e938ff",
        "/projects/workspace?from=bookmark",
        "/projects/assets/test.js",
        "/library",
        "/library/",
        "/library/discover",
        "/library/import",
        "/library/d4464fe5-f670-41c5-a3a0-becd71e938ff",
        "/workspace",
        "/workspace/",
        "/workspace/uploads",
        "/workspace/uploads/d4464fe5-f670-41c5-a3a0-becd71e938ff",
        "/workspace?from=bookmark",
    ] {
        let response = get(path).await.unwrap();
        assert!(response.status().is_success(), "{path}");
        let expected = if path == "/projects/assets/test.js" {
            script
        } else {
            index
        };
        assert_eq!(response.text().await.unwrap(), expected, "{path}");
    }
    for path in [
        "/projects/does-not-exist",
        "/projects/workspace/does-not-exist",
        "/projects/library/does-not-exist",
        "/projects/assets/does-not-exist.js",
        "/library/does-not-exist",
        "/library/import/extra",
        "/workspace/does-not-exist",
        "/workspace/uploads/does-not-exist",
    ] {
        assert_eq!(get(path).await.unwrap().status(), 404, "{path}");
    }
    server.abort();
}

#[tokio::test]
async fn library_requires_a_bundled_profile_and_stays_readable_without_storage() {
    let db = OwnerDatabase::fresh().await;
    let (listener, router, _) = start_database(
        &db.database,
        "127.0.0.1:0".parse().unwrap(),
        Config::default(),
    )
    .await
    .unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, router).await });
    let client = reqwest::Client::new();
    let library = format!("{origin}/api/projects/library");
    let response = client.get(&library).send().await.unwrap();
    assert_eq!(response.status(), 401);
    assert_eq!(response.headers()["cache-control"], "private, no-store");
    assert!(response.json::<serde_json::Value>().await.unwrap()["error"].is_string());
    let response = client
        .post(&library)
        .header("X-Prism3D-Upload", "1")
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 401);
    let profile = "d4464fe5-f670-41c5-a3a0-becd71e938ff";
    let response = client
        .get(&library)
        .header("X-Prism3D-Profile", profile)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 200);
    assert_eq!(
        response.json::<serde_json::Value>().await.unwrap(),
        serde_json::json!({ "storage_configured": false, "projects": [] })
    );
    for upload_header in [None, Some("0")] {
        let request = client.post(&library).header("X-Prism3D-Profile", profile);
        let request = if let Some(value) = upload_header {
            request.header("X-Prism3D-Upload", value)
        } else {
            request
        };
        let response = request
            .multipart(reqwest::multipart::Form::new().text("title", "Cross-origin form"))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), 403);
        assert!(response.json::<serde_json::Value>().await.unwrap()["error"].is_string());
    }
    let response = client
        .post(&library)
        .header("X-Prism3D-Profile", profile)
        .header("X-Prism3D-Upload", "1")
        .multipart(
            reqwest::multipart::Form::new()
                .text("import_id", uuid::Uuid::new_v4().to_string())
                .text("title", "Desk bracket")
                .text("source_url", "https://models.example/listing")
                .part(
                    "file",
                    reqwest::multipart::Part::bytes(vec![1]).file_name("fixture.3mf"),
                ),
        )
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 503);
    assert!(response.json::<serde_json::Value>().await.unwrap()["error"].is_string());
    let response = client
        .get(format!("{origin}/api/projects/discover/settings"))
        .header("X-Prism3D-Profile", profile)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 200);
    server.abort();
}
