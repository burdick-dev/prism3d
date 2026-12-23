//! The filament service against a disposable Postgres.

use filament_service::{Mode, Settings, StartError};
use sqlx::PgPool;
use sqlx::migrate::MigrateError;

async fn table_exists(pool: &PgPool, name: &str) -> bool {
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

fn settings(database_url: &str) -> Settings {
    Settings {
        mode: Mode::Bundled,
        database_url: database_url.to_string(),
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
    let postgres = test_support::postgres().await;
    let prism3d_history = || {
        sqlx::query_scalar::<_, i64>("select count(*) from _sqlx_migrations")
            .fetch_one(&workshop.pool)
    };
    let before = prism3d_history().await.expect("prism3d history");
    let (listener, router) = filament_service::start(&settings(&postgres.url))
        .await
        .expect("start");
    assert!(table_exists(&postgres.pool, "_sqlx_migrations").await);
    assert!(!table_exists(&postgres.pool, "printers").await);
    assert!(!table_exists(&workshop.pool, "spools").await);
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

    // A restart finds nothing left to apply.
    filament_service::migrate(&postgres.pool)
        .await
        .expect("migrate again");
}

#[tokio::test]
async fn the_program_requires_a_database_url_before_connecting() {
    const PUBLIC_URL: &str = "https://prism3d.example";
    let mut command = std::process::Command::new(env!("CARGO_BIN_EXE_filament-service"));
    command.env_clear();
    if let Some(profile) = std::env::var_os("LLVM_PROFILE_FILE") {
        command.env("LLVM_PROFILE_FILE", profile);
    }
    let missing = command
        .env("FILAMENT_MODE", "standalone")
        .env("PRISM3D_PUBLIC_URL", PUBLIC_URL)
        .env("FILAMENT_CATALOG", "/nonexistent/catalog")
        .env("RUST_LOG", "error")
        .output()
        .expect("start without a database URL");
    assert_eq!(
        missing.status.code(),
        Some(1),
        "{}",
        String::from_utf8_lossy(&missing.stdout)
    );

    let host = test_support::postgres().await;
    let run = |inventory: Option<&'static str>, host: Option<String>| {
        filament_service::run(move |name| match name {
            "DATABASE_URL" => host.clone(),
            "PRISM3D_FILAMENT_DATABASE_URL" => inventory.map(str::to_owned),
            "FILAMENT_MODE" => Some("standalone".into()),
            "PRISM3D_SESSION_KEY" => Some("YWJjZGVmZ2hpamtsbW5vcHFyc3R1dnd4eXowMTIzNDU=".into()),
            "PRISM3D_PUBLIC_URL" => Some(PUBLIC_URL.into()),
            "FILAMENT_CATALOG" => Some("/nonexistent/catalog".into()),
            _ => None,
        })
    };
    assert!(matches!(
        run(None, Some(host.url.clone())).await,
        Err(StartError::Refused(_))
    ));
    assert!(matches!(
        run(Some("not an inventory URL"), None).await,
        Err(StartError::MissingHostDatabase)
    ));
    assert!(matches!(
        run(Some("not an inventory URL"), Some(host.url.clone())).await,
        Err(StartError::Database(_))
    ));
}

#[tokio::test]
async fn standalone_entry_point_serves_from_two_fresh_owner_databases() {
    let (host, inventory) = tokio::join!(test_support::postgres(), test_support::postgres());
    let reserved = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = reserved.local_addr().unwrap();
    let (host_url, inventory_url) = (host.url.clone(), inventory.url.clone());
    drop(reserved);
    let mut service = tokio::spawn(async move {
        filament_service::run(|name| match name {
            "FILAMENT_MODE" => Some("standalone".into()),
            "DATABASE_URL" => Some(host_url.clone()),
            "PRISM3D_FILAMENT_DATABASE_URL" => Some(inventory_url.clone()),
            "FILAMENT_BIND" => Some(address.to_string()),
            "PRISM3D_PUBLIC_URL" => Some(format!("http://localhost:{}", address.port())),
            "PRISM3D_SESSION_KEY" => Some("YWJjZGVmZ2hpamtsbW5vcHFyc3R1dnd4eXowMTIzNDU=".into()),
            "FILAMENT_CATALOG" => Some("/nonexistent/catalog".into()),
            _ => None,
        })
        .await
    });
    let health = format!("http://{address}/api/filament/health");
    let response = tokio::time::timeout(std::time::Duration::from_secs(20), async {
        loop {
            tokio::select! {
                result = &mut service => panic!("standalone stopped during startup: {result:?}"),
                result = reqwest::get(&health) => {
                    if let Ok(response) = result {
                        return response;
                    }
                }
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("standalone Filament starts");
    assert_eq!(response.status(), 200);
    assert_eq!(response.text().await.unwrap(), "ok");
    assert!(table_exists(&host.pool, "profiles").await);
    assert!(!table_exists(&host.pool, "spools").await);
    assert!(!table_exists(&inventory.pool, "profiles").await);
    assert!(table_exists(&inventory.pool, "spools").await);
    service.abort();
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
    assert_eq!(default.database_url, "postgres://db");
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

fn configured(database: &str, mode: &str) -> Result<Settings, String> {
    Settings::from_lookup(|key| match key {
        "PRISM3D_FILAMENT_DATABASE_URL" => Some(database.into()),
        "PRISM3D_PUBLIC_URL" => Some("https://stock.example".into()),
        "FILAMENT_MODE" => Some(mode.into()),
        _ => None,
    })
}

#[test]
fn standalone_requires_explicit_mode_and_defaults_to_loopback() {
    let database = "postgres://unused";
    assert_eq!(configured(database, "bundled").unwrap().mode, Mode::Bundled);
    for invalid in ["", "auto", "standalon"] {
        assert_eq!(
            configured(database, invalid).unwrap_err(),
            "FILAMENT_MODE must be bundled, standalone or home-assistant"
        );
    }
    let standalone = configured(database, "standalone").unwrap();
    assert_eq!(standalone.mode, Mode::Standalone);
    assert_eq!(standalone.bind.to_string(), "127.0.0.1:8080");
}

#[tokio::test]
async fn app_requires_its_own_host_and_supervisor_configuration_before_connecting() {
    let database = "not a database URL";
    let app = configured(database, "home-assistant").unwrap();
    assert_eq!(app.mode, Mode::HomeAssistant);
    assert_eq!(app.bind.to_string(), "0.0.0.0:8099");
    assert_eq!(
        logged(filament_service::start(&app).await),
        "the Home Assistant App requires Supervisor ingress"
    );
    let verifier = prism3d_identity::ingress::Ingress::fixture(1);
    assert_eq!(
        logged(
            filament_service::start_home_assistant(&settings(database), verifier, |_| None).await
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
    let mut standalone = settings("postgres://unused");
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
    let (standalone, host) = tokio::join!(test_support::postgres(), test_support::postgres());
    let mut config = configured(&standalone.url, "standalone").unwrap();
    config.bind.set_port(0);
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
        assert!(!table_exists(&standalone.pool, table).await, "{table}");
    }
    assert!(table_exists(&host.pool, "profiles").await);
    assert!(!table_exists(&host.pool, "spools").await);
    // A spawned printer worker logs failed reads rather than failing HTTP requests.
    // Check the subscriptions separately from the inventory response.
    let listeners: Vec<String> = sqlx::query_scalar(
        "select query from pg_stat_activity where datname = current_database() \
         and pid <> pg_backend_pid() and query ilike 'listen%'",
    )
    .fetch_all(&standalone.pool)
    .await
    .expect("active subscriptions");
    let channels = channels(&listeners);
    let listens = |channel: &str| channels.iter().any(|listened| listened == channel);
    assert!(listens("filament_changes"), "{channels:?}");
    assert!(!listens("printer_positions"), "{channels:?}");

    // Mounting the same inventory in a different release no longer changes its history.
    drop(
        filament_service::start(&settings(&standalone.url))
            .await
            .unwrap(),
    );
}

#[tokio::test]
async fn standalone_rejects_one_database_for_both_owners_before_writing_either_history() {
    let db = test_support::postgres().await;
    let config = configured(&db.url, "standalone").unwrap();
    let refused = filament_service::start_with_identity(&config, &db.url, [0; 32], vec![]).await;
    assert!(matches!(refused, Err(StartError::SharedDatabase)));
    assert!(!table_exists(&db.pool, "_sqlx_migrations").await);
}

#[tokio::test]
async fn it_refuses_to_start_when_the_database_url_is_unusable() {
    let refused = filament_service::start(&settings("not a database url")).await;
    assert!(matches!(refused, Err(StartError::Database(_))));
}

#[tokio::test]
async fn it_refuses_to_start_when_its_port_is_taken() {
    let postgres = test_support::postgres().await;
    let taken = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let mut busy = settings(&postgres.url);
    busy.bind = taken.local_addr().expect("address");
    let refused = filament_service::start(&busy).await;
    let Err(StartError::Bind(error)) = refused else {
        panic!("not refused for its port");
    };
    assert_eq!(error.kind(), std::io::ErrorKind::AddrInUse);
}

#[tokio::test]
async fn bundled_startup_refuses_to_adopt_the_workshop_database() {
    let (host, machines) = tokio::join!(
        test_support::host_database(),
        test_support::machines_database()
    );
    for peer in [&host, &machines] {
        let refused = filament_service::start(&settings(&peer.url)).await;
        assert!(matches!(
            refused,
            Err(StartError::Migration(
                MigrateError::VersionMismatch(1) | MigrateError::VersionMissing(_)
            ))
        ));
        assert!(!table_exists(&peer.pool, "spools").await);
    }
}

#[tokio::test]
async fn it_refuses_to_start_when_a_migration_fails() {
    let postgres = test_support::postgres().await;
    // A history table that is not one: the migrator cannot read it, so nothing may start.
    sqlx::query("create table _sqlx_migrations (unexpected int)")
        .execute(&postgres.pool)
        .await
        .expect("create a broken history");
    let refused = filament_service::start(&settings(&postgres.url)).await;
    assert!(matches!(refused, Err(StartError::Migration(_))));
}
