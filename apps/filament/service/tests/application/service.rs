//! Startup and owner separation against disposable databases.

use filament_service::{
    Database, DatabaseConfig, DatabaseSettingError, Mode, Settings, StartError,
};
use sqlx::PgPool;
use sqlx::migrate::MigrateError;

use super::migrations::relation_exists;
use crate::support::{OwnerDatabase, settings};

async fn pg_table_exists(pool: &PgPool, name: &str) -> bool {
    sqlx::query_scalar::<_, bool>("select to_regclass($1) is not null")
        .bind(name)
        .fetch_one(pool)
        .await
        .expect("look up table")
}

/// The channels that `LISTEN` statements such as `LISTEN "filament_changes"` name.
fn channels(statements: &[String]) -> Vec<String> {
    statements
        .iter()
        .flat_map(|statements| statements.split(';'))
        .filter_map(|statement| statement.split_whitespace().nth(1))
        .map(|channel| channel.trim_matches('"').to_string())
        .collect()
}

/// What the program logs for a start that was refused.
fn logged<T>(refused: Result<T, StartError>) -> String {
    match refused {
        Ok(_) => panic!("it started"),
        Err(error) => error.to_string(),
    }
}

fn postgres_settings(database_url: &str) -> Settings {
    Settings {
        mode: Mode::Bundled,
        database: DatabaseConfig::Postgres(database_url.to_string()),
        public_url: "https://prism3d.example".into(),
        bind: "127.0.0.1:0".parse().expect("address"),
        catalog: "/nonexistent/catalog".into(),
        web_root: "/nonexistent/web".into(),
        tailscale_api: filament_service::DEFAULT_TAILSCALE_API.into(),
    }
}

#[tokio::test]
async fn it_migrates_into_its_own_history_and_then_answers_through_the_proxied_path() {
    let workshop = test_support::host_database().await;
    let inventory = OwnerDatabase::fresh().await;
    let prism3d_history = || {
        sqlx::query_scalar::<_, i64>("select count(*) from _sqlx_migrations")
            .fetch_one(&workshop.pool)
    };
    let before = prism3d_history().await.expect("prism3d history");
    let config = settings(&inventory, "/nonexistent/catalog".into());
    let (listener, router) = filament_service::start(&config).await.expect("start");
    assert!(relation_exists(&inventory.pool, "_sqlx_migrations").await);
    assert!(!relation_exists(&inventory.pool, "printers").await);
    assert!(!pg_table_exists(&workshop.pool, "spools").await);
    assert_eq!(prism3d_history().await.expect("prism3d history"), before);

    let address = listener.local_addr().expect("address");
    tokio::spawn(filament_service::serve(listener, router));
    let response = reqwest::get(format!("http://{address}/api/filament/health"))
        .await
        .expect("request");
    assert_eq!(response.status(), 200);
    assert_eq!(response.text().await.expect("body"), "ok");

    // With no catalog it still starts, and its catalog is empty.
    let overview: serde_json::Value = reqwest::Client::new()
        .get(format!("http://{address}/api/filament/catalog"))
        .header("x-prism3d-role", "guest")
        .send()
        .await
        .expect("request")
        .json()
        .await
        .expect("json");
    assert_eq!(overview["filament_count"], 0);
    assert_eq!(overview["version"], serde_json::Value::Null);
}

#[tokio::test]
async fn an_invalid_postgres_host_opt_in_creates_neither_owner_file() {
    let directory = tempfile::tempdir().unwrap();
    let host = directory.path().join("host.sqlite3");
    let filament = directory.path().join("filament.sqlite3");
    for url in ["", "sqlite:wrong-engine.sqlite3", "postgres://["] {
        let refused = filament_service::run(|name| match name {
            "FILAMENT_MODE" => Some("standalone".into()),
            "DATABASE_URL" => Some(url.into()),
            "PRISM3D_HOST_SQLITE_PATH" => Some(host.to_string_lossy().into_owned()),
            "PRISM3D_FILAMENT_SQLITE_PATH" => Some(filament.to_string_lossy().into_owned()),
            "PRISM3D_SESSION_KEY" => Some("YWJjZGVmZ2hpamtsbW5vcHFyc3R1dnd4eXowMTIzNDU=".into()),
            "PRISM3D_PUBLIC_URL" => Some("https://prism3d.example".into()),
            _ => None,
        })
        .await;
        assert!(match url {
            "postgres://[" => matches!(refused, Err(StartError::HostDatabase(_))),
            _ => matches!(
                refused,
                Err(StartError::Host(prism3d_host::StartupError::DatabaseUrl))
            ),
        });
        assert!(!host.exists());
        assert!(!filament.exists());
    }
}

#[tokio::test]
async fn standalone_starts_a_real_sqlite_file_without_an_owner_database_url() {
    let host = test_support::postgres().await;
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("filament.sqlite");
    let config = Settings::from_lookup(|name| match name {
        "FILAMENT_MODE" => Some("standalone".into()),
        "DATABASE_URL" => Some(host.url.clone()),
        "PRISM3D_FILAMENT_SQLITE_PATH" => Some(path.to_str().unwrap().into()),
        "PRISM3D_PUBLIC_URL" => Some("https://prism3d.example".into()),
        "FILAMENT_BIND" => Some("127.0.0.1:0".into()),
        "FILAMENT_CATALOG" | "FILAMENT_WEB_ROOT" => Some("/nonexistent".into()),
        _ => None,
    })
    .unwrap();
    assert_eq!(config.database, DatabaseConfig::Sqlite(path.clone()));
    assert!(!path.exists());
    let (listener, router) =
        filament_service::start_with_identity(&config, &host.url, [0; 32], vec![])
            .await
            .expect("start with SQLite inventory and PostgreSQL Host");
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(filament_service::serve(listener, router));
    let response = reqwest::get(format!("http://{address}/api/filament/places"))
        .await
        .unwrap();
    assert_eq!(response.status(), 200);
    assert_eq!(
        response.json::<serde_json::Value>().await.unwrap(),
        serde_json::json!({"places": [], "not_placed": []})
    );
    server.abort();
    let metadata = tokio::fs::metadata(&path).await.unwrap();
    assert!(metadata.is_file());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(metadata.permissions().mode() & 0o077, 0);
    }
    let file = sqlx::sqlite::SqliteConnectOptions::new()
        .filename(&path)
        .read_only(true);
    let pool = sqlx::sqlite::SqlitePoolOptions::new()
        .connect_with(file)
        .await
        .unwrap();
    assert!(relation_exists(&Database::Sqlite(pool), "spools").await);
    assert!(!pg_table_exists(&host.pool, "spools").await);
}

#[tokio::test]
async fn sqlite_does_not_start_when_its_owner_file_cannot_be_created() {
    let directory = tempfile::tempdir().unwrap();
    let mut settings = configured(None, "bundled").unwrap();
    settings.catalog = test_support::catalog().to_path_buf();
    let path = directory.path().join("absent").join("inventory.sqlite");
    settings.database = DatabaseConfig::Sqlite(path.clone());
    let failed = filament_service::start(&settings).await;
    assert!(matches!(failed, Err(StartError::Database(_))));
    assert!(!path.exists());
}

#[tokio::test]
async fn standalone_entry_point_serves_from_two_fresh_owner_databases() {
    let (host, inventory) = tokio::join!(test_support::postgres(), OwnerDatabase::fresh());
    let reserved = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = reserved.local_addr().unwrap();
    drop(reserved);
    let service = filament_service::run(|name| match name {
        "FILAMENT_MODE" => Some("standalone".into()),
        "DATABASE_URL" => Some(host.url.clone()),
        "FILAMENT_BIND" => Some(address.to_string()),
        "PRISM3D_PUBLIC_URL" => Some(format!("http://localhost:{}", address.port())),
        "PRISM3D_SESSION_KEY" => Some("YWJjZGVmZ2hpamtsbW5vcHFyc3R1dnd4eXowMTIzNDU=".into()),
        "FILAMENT_CATALOG" => Some("/nonexistent/catalog".into()),
        _ => inventory.setting(name),
    });
    tokio::pin!(service);
    let health = format!("http://{address}/api/filament/health");
    let (status, body) = tokio::select! {
        result = &mut service => panic!("standalone stopped during startup: {result:?}"),
        response = tokio::time::timeout(std::time::Duration::from_secs(20), wait_for_health(&health)) => {
            response.expect("standalone Filament starts")
        }
    };
    assert_eq!(status, 200);
    assert_eq!(body, "ok");
    assert!(pg_table_exists(&host.pool, "profiles").await);
    assert!(!pg_table_exists(&host.pool, "spools").await);
    assert!(!relation_exists(&inventory.pool, "profiles").await);
    assert!(relation_exists(&inventory.pool, "spools").await);
}

async fn wait_for_health(url: &str) -> (reqwest::StatusCode, String) {
    loop {
        if let Ok(response) = reqwest::get(url).await {
            return (response.status(), response.text().await.unwrap());
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
}

#[tokio::test]
async fn the_program_refuses_to_start_on_an_invalid_public_origin_or_bind_address() {
    // prism3d's rule, so both services agree on the address a label opens.
    let public = "PRISM3D_PUBLIC_URL must be an https origin, or http on localhost";
    for url in [
        None,
        Some("prism3d.example"),
        Some("https://prism3d.example/filament"),
        Some("https://prism3d.example:bad"),
        Some("https://someone@prism3d.example"),
        Some("http://prism3d.example"),
    ] {
        let refused = filament_service::run(|name| match name {
            "PRISM3D_FILAMENT_DATABASE_URL" => Some("postgres://unused".to_string()),
            "FILAMENT_MODE" => Some("standalone".into()),
            "PRISM3D_PUBLIC_URL" => url.map(str::to_string),
            _ => None,
        })
        .await;
        assert_eq!(logged(refused), public, "{url:?}");
    }

    let bad_bind = filament_service::run(|name| match name {
        "PRISM3D_FILAMENT_DATABASE_URL" => Some("postgres://unused".to_string()),
        "PRISM3D_PUBLIC_URL" => Some("https://prism3d.example".to_string()),
        "FILAMENT_MODE" => Some("standalone".into()),
        "FILAMENT_BIND" => Some("port 8080".to_string()),
        _ => None,
    })
    .await;
    assert_eq!(logged(bad_bind), "FILAMENT_BIND must be an ip:port address");
}

#[tokio::test]
async fn the_program_refuses_bundled_mode_before_opening_a_database() {
    let bundled =
        filament_service::run(|name| (name == "FILAMENT_MODE").then(|| "bundled".into())).await;
    assert_eq!(
        logged(bundled),
        "bundled Filament is served by prism3d; configure PRISM3D_FILAMENT_DATABASE_URL"
    );
}

#[test]
fn it_listens_on_port_8080_and_reads_the_baked_in_catalog_unless_told_otherwise() {
    let url = || Some("postgres://db".to_string());
    let default = Settings::from_lookup(|name| match name {
        "DATABASE_URL" => Some("postgres://host".into()),
        "PRISM3D_FILAMENT_DATABASE_URL" => url(),
        "PRISM3D_PUBLIC_URL" => Some("https://prism3d.example/".to_string()),
        _ => None,
    })
    .expect("settings");
    assert_eq!(default.mode, Mode::Bundled);
    assert_eq!(
        default.database,
        DatabaseConfig::Postgres("postgres://db".into())
    );
    assert_eq!(default.public_url, "https://prism3d.example");
    assert_eq!(default.bind.to_string(), "0.0.0.0:8080");
    assert_eq!(
        default.catalog,
        std::path::Path::new(filament_service::DEFAULT_CATALOG)
    );
    assert_eq!(
        default.web_root,
        std::path::Path::new(filament_service::DEFAULT_WEB_ROOT)
    );
    assert_eq!(default.tailscale_api, "https://api.tailscale.com");
    let chosen = Settings::from_lookup(|name| match name {
        "PRISM3D_FILAMENT_DATABASE_URL" => url(),
        "PRISM3D_PUBLIC_URL" => Some("http://127.0.0.1:8080".to_string()),
        "FILAMENT_BIND" => Some("127.0.0.1:9000".to_string()),
        "FILAMENT_CATALOG" => Some("/data/catalog".to_string()),
        "FILAMENT_WEB_ROOT" => Some("/srv/filament".to_string()),
        "TAILSCALE_API_URL" => Some("http://127.0.0.1:9100".to_string()),
        _ => None,
    })
    .expect("settings");
    assert_eq!(chosen.bind.to_string(), "127.0.0.1:9000");
    assert_eq!(chosen.catalog, std::path::Path::new("/data/catalog"));
    assert_eq!(chosen.web_root, std::path::Path::new("/srv/filament"));
    assert_eq!(chosen.tailscale_api, "http://127.0.0.1:9100");
}

fn configured(database: Option<&str>, mode: &str) -> Result<Settings, StartError> {
    Settings::from_lookup(|key| match key {
        "PRISM3D_FILAMENT_DATABASE_URL" => database.map(str::to_owned),
        "PRISM3D_PUBLIC_URL" => Some("https://stock.example".into()),
        "FILAMENT_MODE" => Some(mode.into()),
        _ => None,
    })
}

#[test]
fn standalone_requires_explicit_mode_and_defaults_to_loopback() {
    let database = Some("postgres://unused");
    assert_eq!(configured(database, "bundled").unwrap().mode, Mode::Bundled);
    for invalid in ["", "auto", "standalon"] {
        assert_eq!(
            configured(database, invalid).unwrap_err().to_string(),
            "FILAMENT_MODE must be bundled, standalone or home-assistant"
        );
    }
    let standalone = configured(database, "standalone").unwrap();
    assert_eq!(standalone.mode, Mode::Standalone);
    assert_eq!(standalone.bind.to_string(), "127.0.0.1:8080");
}

#[tokio::test]
async fn app_requires_its_own_host_and_supervisor_configuration_before_connecting() {
    let database = "postgres://unused";
    let app = configured(Some(database), "home-assistant").unwrap();
    assert_eq!(app.mode, Mode::HomeAssistant);
    assert_eq!(app.bind.to_string(), "0.0.0.0:8099");
    assert_eq!(
        logged(filament_service::start(&app).await),
        "the Home Assistant App requires Supervisor ingress"
    );
    let verifier = prism3d_identity::ingress::Ingress::fixture(1);
    assert_eq!(
        logged(
            filament_service::start_home_assistant(&postgres_settings(database), verifier, |_| {
                None
            })
            .await
        ),
        "Supervisor ingress requires the Home Assistant App database",
        "a bundled database must not start in App mode"
    );
    for (token, error) in [
        (None, "SUPERVISOR_TOKEN"),
        (Some("fixture"), "FILAMENT_INTEGRATION_BIND"),
    ] {
        let refused = filament_service::run(|name| match name {
            "PRISM3D_FILAMENT_DATABASE_URL" => Some(database.into()),
            "PRISM3D_PUBLIC_URL" => Some(app.public_url.clone()),
            "FILAMENT_MODE" => Some("home-assistant".into()),
            "PRISM3D_SESSION_KEY" => Some("not a fallback".into()),
            "SUPERVISOR_TOKEN" => token.map(str::to_owned),
            "FILAMENT_INTEGRATION_BIND" => Some("invalid".into()),
            _ => None,
        })
        .await;
        let reason = logged(refused);
        assert!(reason.starts_with(error), "{reason}");
    }
}

#[tokio::test]
async fn standalone_cannot_start_in_proxy_identity_mode_even_on_loopback() {
    let mut standalone = postgres_settings("postgres://unused");
    standalone.mode = Mode::Standalone;
    for address in ["0.0.0.0:8080", "127.0.0.1:8080"] {
        standalone.bind = address.parse().unwrap();
        assert_eq!(
            logged(filament_service::start(&standalone).await),
            "standalone Filament requires local sign-in configuration"
        );
    }
}

#[tokio::test]
async fn standalone_starts_with_separate_empty_inventory_and_host_databases() {
    let (standalone, host) = tokio::join!(OwnerDatabase::fresh(), test_support::postgres());
    let mut config = settings(&standalone, "/nonexistent/catalog".into());
    config.mode = Mode::Standalone;
    let mut key = [0; 32];
    getrandom::fill(&mut key).unwrap();
    let (listener, router) = filament_service::start_with_identity(&config, &host.url, key, vec![])
        .await
        .expect("start");
    let address = listener.local_addr().unwrap();
    tokio::spawn(filament_service::serve(listener, router));
    let response = reqwest::Client::new()
        .get(format!("http://{address}/api/filament/places"))
        .header("x-prism3d-role", "guest")
        .send()
        .await
        .expect("places");
    assert_eq!(response.status(), 200);
    assert_eq!(
        response.json::<serde_json::Value>().await.unwrap(),
        serde_json::json!({ "places": [], "not_placed": [] })
    );
    for table in [
        "printers",
        "printer_positions",
        "jobs",
        "profiles",
        "ai_providers",
        "home_assistant_connection",
    ] {
        assert!(!relation_exists(&standalone.pool, table).await, "{table}");
    }
    assert!(pg_table_exists(&host.pool, "profiles").await);
    assert!(!pg_table_exists(&host.pool, "spools").await);
    if let Database::Postgres(pool) = &standalone.pool {
        assert_postgres_subscriptions(pool).await;
    }

    // Mounting the same inventory in a different release no longer changes its history.
    config.mode = Mode::Bundled;
    drop(filament_service::start(&config).await.unwrap());
}

async fn assert_postgres_subscriptions(pool: &PgPool) {
    // pg_stat_activity can show a stray listener even when HTTP requests succeed.
    let listeners: Vec<String> = sqlx::query_scalar(
        "select query from pg_stat_activity where datname = current_database() \
         and pid <> pg_backend_pid() and query ilike 'listen%'",
    )
    .fetch_all(pool)
    .await
    .expect("active subscriptions");
    let channels = channels(&listeners);
    let listens = |channel: &str| channels.iter().any(|listened| listened == channel);
    assert!(listens("filament_changes"), "{channels:?}");
    assert!(!listens("printer_positions"), "{channels:?}");
}

#[tokio::test]
async fn standalone_rejects_one_database_for_both_owners_before_writing_either_history() {
    let db = test_support::postgres().await;
    let config = configured(Some(&db.url), "standalone").unwrap();
    let refused = filament_service::start_with_identity(&config, &db.url, [0; 32], vec![]).await;
    assert!(matches!(refused, Err(StartError::SharedDatabase)));
    assert!(!pg_table_exists(&db.pool, "_sqlx_migrations").await);
}

#[test]
fn an_invalid_explicit_postgres_url_never_selects_sqlite() {
    for url in [
        "",
        " ",
        "postgres://",
        "postgres://[invalid",
        "sqlite://wrong",
    ] {
        for release in ["bundled", "standalone", "home-assistant"] {
            assert!(matches!(
                configured(Some(url), release),
                Err(StartError::DatabaseSetting(DatabaseSettingError::Url))
            ));
        }
    }
}

#[test]
fn explicitly_invalid_sqlite_paths_are_refused() {
    for path in ["", ":memory:"] {
        assert!(matches!(
            Settings::from_lookup(
                |key| (key == "PRISM3D_FILAMENT_SQLITE_PATH").then(|| path.into())
            ),
            Err(StartError::DatabaseSetting(DatabaseSettingError::Path))
        ));
    }
}

#[test]
fn a_debug_diagnostic_for_database_config_does_not_disclose_the_postgres_password() {
    let database =
        DatabaseConfig::Postgres("postgres://fixture:private-password@db/filament".into());
    assert_eq!(format!("{database:?}"), "Postgres([redacted])");
    let sqlite = DatabaseConfig::Sqlite("fixture.sqlite3".into());
    assert_eq!(format!("{sqlite:?}"), "Sqlite(\"fixture.sqlite3\")");
}

#[tokio::test]
async fn it_refuses_to_start_when_its_port_is_taken() {
    let inventory = OwnerDatabase::fresh().await;
    let taken = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let mut busy = settings(&inventory, "/nonexistent/catalog".into());
    busy.bind = taken.local_addr().expect("address");
    let refused = filament_service::start(&busy).await;
    let Err(StartError::Bind(error)) = refused else {
        panic!("not refused for its port");
    };
    assert_eq!(error.kind(), std::io::ErrorKind::AddrInUse);
}

// The peer migration histories are PostgreSQL histories, not Filament's SQLite baseline.
#[tokio::test]
async fn bundled_startup_refuses_to_adopt_the_workshop_database() {
    let (host, machines) = tokio::join!(
        test_support::host_database(),
        test_support::machines_database()
    );
    for peer in [&host, &machines] {
        let refused = filament_service::start(&postgres_settings(&peer.url)).await;
        assert!(matches!(
            refused,
            Err(StartError::Migration(
                MigrateError::VersionMismatch(1) | MigrateError::VersionMissing(_)
            ))
        ));
        assert!(!pg_table_exists(&peer.pool, "spools").await);
    }
}

#[tokio::test]
async fn it_refuses_to_start_when_a_migration_fails() {
    let inventory = OwnerDatabase::fresh().await;
    // A history table that is not one: the migrator cannot read it, so nothing may start.
    crate::owner_sql!(
        &inventory.pool,
        sqlx::query("create table _sqlx_migrations (unexpected int)"),
        execute
    )
    .expect("create a broken history");
    let refused =
        filament_service::start(&settings(&inventory, "/nonexistent/catalog".into())).await;
    assert!(matches!(refused, Err(StartError::Migration(_))));
}
