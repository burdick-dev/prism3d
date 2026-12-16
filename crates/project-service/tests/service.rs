//! Startup against an empty, disposable Postgres without other Prism3D services.

use std::process::Command;

use project_service::start;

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
        let server = tokio::spawn(project_service::serve(listener, router));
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
    assert!(error.starts_with("database migration failed"), "{error}");
}

#[tokio::test]
async fn startup_reports_connection_and_bind_failures() {
    let bind = "127.0.0.1:0".parse().expect("bind");
    let error = start("not a database url", bind)
        .await
        .expect_err("invalid database URL");
    assert!(error.starts_with("database connection failed"), "{error}");

    let postgres = test_support::postgres().await;
    let taken = tokio::net::TcpListener::bind(bind).await.expect("bind");
    let error = start(&postgres.url, taken.local_addr().expect("address"))
        .await
        .expect_err("port taken");
    assert!(error.starts_with("bind failed"), "{error}");
}
