//! Startup against an empty, disposable Postgres without other Prism3D services.

use std::net::SocketAddr;
use std::process::Stdio;
use std::time::Duration;

use project_service::{Config, StartError, start, start_configured};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::{Child, Command};
use tokio::time::{Instant, timeout, timeout_at};

#[path = "service/owner_database.rs"]
mod owner_database;

#[tokio::test]
async fn the_binary_rejects_bad_deployment_settings() {
    let db = test_support::postgres().await;
    let storage = storage_data();
    for (setting, value) in [
        ("DATABASE_URL", None),
        ("PROJECT_BIND", Some("not an address")),
        ("DATABASE_URL", Some("not a database url")),
        ("PROJECT_STORAGE_DATA_DIR", None),
    ] {
        let mut command = service_command(&db.url, storage.path());
        if let Some(value) = value {
            command.env(setting, value);
        } else {
            command.env_remove(setting);
        }
        assert_startup_refused(command, &format!("{setting}={value:?}")).await;
    }
    assert!(
        !has_migration_history(&db.pool).await,
        "bad settings must not migrate the database"
    );

    // Each refusal changes just one setting from this working deployment.
    let mut service = service_command(&db.url, storage.path())
        .spawn()
        .expect("start project-service");
    check_health(&mut service).await;
    service.kill().await.expect("stop project-service");
}

#[cfg(unix)]
#[tokio::test]
async fn private_staging_reopens_only_a_stale_socket_in_a_private_directory() {
    use std::io::ErrorKind;
    use std::os::unix::fs::PermissionsExt;
    use tokio::fs;
    let postgres = test_support::postgres().await;
    let private = || async {
        project_service::start_with_staging(
            &postgres.url,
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

    let db = test_support::postgres().await;
    let dir = tempfile::Builder::new().prefix("").tempdir().unwrap();
    let storage = storage_data();
    let mut command = service_command(&db.url, storage.path());
    command.env("PROJECT_STAGING_DIR", dir.path());
    fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o755))
        .await
        .unwrap();
    // The bind test above checks the typed permission error; this one checks process refusal.
    assert_startup_refused(command, "non-private staging directory").await;
    assert!(
        has_migration_history(&db.pool).await,
        "startup must get past the database before refusing the staging directory"
    );
    let error = fs::symlink_metadata(dir.path().join("staging.sock"))
        .await
        .expect_err("refused startup must not leave a staging socket");
    assert_eq!(error.kind(), ErrorKind::NotFound);
}

async fn has_migration_history(pool: &sqlx::PgPool) -> bool {
    sqlx::query_scalar("select to_regclass('public._sqlx_migrations') is not null")
        .fetch_one(pool)
        .await
        .expect("read the migration history")
}

fn storage_data() -> tempfile::TempDir {
    let storage = tempfile::tempdir().unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(storage.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
    }
    std::fs::create_dir(storage.path().join("library")).unwrap();
    storage
}

fn service_command(database: &str, storage_data: &std::path::Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_project-service"));
    command.env_clear();
    if let Some(profile) = std::env::var_os("LLVM_PROFILE_FILE") {
        command.env("LLVM_PROFILE_FILE", profile);
    }
    command
        .env("DATABASE_URL", database)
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

    let postgres = test_support::postgres().await;
    let directory = tempfile::Builder::new().prefix("").tempdir().unwrap();
    tokio::fs::set_permissions(directory.path(), std::fs::Permissions::from_mode(0o700))
        .await
        .unwrap();
    let storage = storage_data();
    let mut service = service_command(&postgres.url, storage.path())
        .env("PROJECT_STAGING_DIR", directory.path())
        .spawn()
        .expect("start project-service");
    check_health(&mut service).await;
    check_private_listener(directory.path()).await;
    stop(&mut service).await;
}

#[cfg(unix)]
#[tokio::test]
async fn the_binary_serves_without_staging_when_the_directory_is_empty() {
    let postgres = test_support::postgres().await;
    let directory = tempfile::tempdir().unwrap();
    let storage = storage_data();
    let mut service = service_command(&postgres.url, storage.path())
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
async fn a_missing_owner_url_is_reported_even_while_the_catalog_is_in_use() {
    let storage = storage_data();
    let path = storage.path().canonicalize().unwrap();
    let held = prism3d_storage::directory(&path).unwrap();
    held.try_lock().unwrap();
    let refused = service_command("", storage.path())
        .env_remove("DATABASE_URL")
        .output()
        .await
        .unwrap();
    assert_eq!(refused.status.code(), Some(1));
    let output = String::from_utf8(refused.stdout).unwrap();
    let message = output
        .lines()
        .last()
        .and_then(|line| line.rsplit_once(": "))
        .map(|(_, message)| message);
    assert_eq!(message, Some("DATABASE_URL is required"));
    assert!(!path.join("catalog.sqlite3").exists());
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

async fn check_health(service: &mut Child) {
    let address = ready_address(service).await;
    let response = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(5))
        .build()
        .expect("client")
        .get(format!("http://{address}/health"))
        .send()
        .await
        .expect("health request");
    assert_eq!(response.status(), 200);
    assert_eq!(response.text().await.expect("health body"), "ok");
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
    let postgres = test_support::postgres().await;
    let bind = "127.0.0.1:0".parse().expect("bind");
    let (listener, router) = start(&postgres.url, bind).await.expect("start");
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
    let error = start("not a database url", bind)
        .await
        .expect_err("invalid database URL");
    assert!(matches!(error, StartError::Connect(_)), "{error}");

    let postgres = test_support::postgres().await;
    let taken = tokio::net::TcpListener::bind(bind).await.expect("bind");
    let error = start(&postgres.url, taken.local_addr().expect("address"))
        .await
        .expect_err("port taken");
    assert!(matches!(error, StartError::Bind(_)), "{error}");
}

#[tokio::test]
async fn serves_the_projects_shell_and_assets_without_falling_back_for_unknown_paths() {
    let postgres = test_support::postgres().await;
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/web");
    let config =
        Config::from_lookup(|key| (key == "PROJECT_WEB_ROOT").then(|| root.into())).unwrap();
    let (listener, router) =
        start_configured(&postgres.url, "127.0.0.1:0".parse().unwrap(), config)
            .await
            .unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, router).await });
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
}

#[tokio::test]
async fn library_requires_a_bundled_profile_and_stays_readable_without_storage() {
    let postgres = test_support::postgres().await;
    let (listener, router) = start(&postgres.url, "127.0.0.1:0".parse().unwrap())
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
