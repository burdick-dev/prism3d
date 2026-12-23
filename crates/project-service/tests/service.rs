//! Startup against an empty, disposable Postgres without other Prism3D services.

use std::process::Command;

use project_service::Config;
use project_service::StartError;
use project_service::start;
use project_service::start_configured;

#[test]
fn the_binary_rejects_bad_deployment_settings() {
    for (database, bind, expected) in [
        (None, None, "DATABASE_URL is required"),
        (
            Some("postgres://unused"),
            Some("not an address"),
            "PROJECT_BIND must be an ip:port address",
        ),
        (
            Some("not a database url"),
            None,
            "database connection failed",
        ),
    ] {
        let mut command = Command::new(env!("CARGO_BIN_EXE_project-service"));
        command
            .env_remove("DATABASE_URL")
            .env_remove("PROJECT_BIND")
            .env_remove("PROJECT_DISCOVER_KEY")
            .env_remove("PROJECT_DISCOVER_COMMUNITIES")
            .env("RUST_LOG", "error");
        if let Some(database) = database {
            command.env("DATABASE_URL", database);
        }
        if let Some(bind) = bind {
            command.env("PROJECT_BIND", bind);
        }
        let output = command.output().expect("run project-service");
        assert!(!output.status.success());
        let message = String::from_utf8_lossy(&output.stdout);
        assert!(message.contains(expected), "{message}");
    }
}

#[cfg(unix)]
#[tokio::test]
async fn private_staging_reopens_only_a_stale_socket_in_a_private_directory() {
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
    assert!(private().await.bind(dir.path()).await.is_err());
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
    use std::os::unix::fs::PermissionsExt;

    let db = test_support::postgres().await;
    let dir = tempfile::tempdir().unwrap();
    tokio::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o755))
        .await
        .unwrap();
    let mut command = tokio::process::Command::new(env!("CARGO_BIN_EXE_project-service"));
    command
        .env_remove("RUST_LOG")
        .env("DATABASE_URL", &db.url)
        .env("PROJECT_BIND", "127.0.0.1:0")
        .env("PROJECT_STAGING_DIR", dir.path())
        .kill_on_drop(true);
    let output = tokio::time::timeout(std::time::Duration::from_secs(10), command.output())
        .await
        .expect("an unsafe staging directory must prevent startup")
        .unwrap();
    assert!(!output.status.success());
    let log = String::from_utf8_lossy(&output.stdout);
    assert!(
        log.contains("could not open private staging socket"),
        "{log}"
    );
    assert!(
        log.contains("expected a private staging directory"),
        "{log}"
    );
    assert!(!dir.path().join("staging.sock").exists());
}

#[cfg(unix)]
async fn check_private_listener(directory: &std::path::Path) {
    let private = reqwest::Client::builder()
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
    use std::process::Stdio;
    use std::time::Duration;

    use tokio::io::AsyncBufReadExt;
    use tokio::io::BufReader;
    use tokio::time::Instant;
    use tokio::time::timeout;
    use tokio::time::timeout_at;

    let postgres = test_support::postgres().await;
    let directory = tempfile::Builder::new().prefix("").tempdir().unwrap();
    tokio::fs::set_permissions(directory.path(), std::fs::Permissions::from_mode(0o700))
        .await
        .unwrap();
    let mut service = tokio::process::Command::new(env!("CARGO_BIN_EXE_project-service"))
        .env("DATABASE_URL", &postgres.url)
        .env("PROJECT_STAGING_DIR", directory.path())
        .env("PROJECT_BIND", "127.0.0.1:0")
        .env_remove("PROJECT_DISCOVER_KEY")
        .env_remove("PROJECT_DISCOVER_COMMUNITIES")
        .env("RUST_LOG", "project_service=info")
        .env("NO_COLOR", "1")
        .stdout(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .expect("start project-service");

    let mut output = BufReader::new(service.stdout.take().expect("stdout")).lines();
    let ready_by = Instant::now() + Duration::from_secs(10);
    let address = loop {
        let line = timeout_at(ready_by, output.next_line())
            .await
            .expect("project-service should start listening")
            .expect("startup log")
            .expect("project-service exited before listening");
        if let Some((_, address)) = line.split_once("address=Ok(") {
            break address.trim_end_matches(')').to_owned();
        }
    };
    let response = reqwest::Client::builder()
        .timeout(Duration::from_secs(5))
        .build()
        .expect("client")
        .get(format!("http://{address}/health"))
        .send()
        .await
        .expect("health request");
    assert_eq!(response.status(), 200);
    assert_eq!(response.text().await.expect("health body"), "ok");
    check_private_listener(directory.path()).await;

    let pid = service.id().expect("project-service PID").to_string();
    let sent = Command::new("kill")
        .args(["-TERM", &pid])
        .status()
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
async fn it_applies_its_own_migration_history_and_answers() {
    let postgres = test_support::postgres().await;
    let bind = "127.0.0.1:0".parse().expect("bind");
    for _ in 0..2 {
        let (listener, router) = start(&postgres.url, bind).await.expect("start");
        let histories = sqlx::query_scalar::<_, String>(
            "select tablename::text from pg_tables
             where schemaname = 'public'
             and tablename in ('_project_migrations', '_sqlx_migrations', '_filament_migrations')",
        )
        .fetch_all(&postgres.pool)
        .await
        .expect("migration history");
        assert_eq!(histories, ["_project_migrations"]);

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
}

#[tokio::test]
async fn a_failed_migration_prevents_the_service_from_trying_to_bind() {
    let postgres = test_support::postgres().await;
    sqlx::query("create table _project_migrations (unexpected int)")
        .execute(&postgres.pool)
        .await
        .expect("create unusable migration history");

    let taken = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("take the service port");
    let error = start(&postgres.url, taken.local_addr().expect("address"))
        .await
        .expect_err("startup must fail");
    assert!(matches!(error, StartError::Migrate(_)), "{error}");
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
