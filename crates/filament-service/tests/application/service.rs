//! The filament service against a disposable Postgres.

use filament_service::{Mode, Settings};
use sqlx::PgPool;

async fn table_exists(pool: &PgPool, name: &str) -> bool {
    sqlx::query_scalar::<_, bool>("select to_regclass($1) is not null")
        .bind(name)
        .fetch_one(pool)
        .await
        .expect("look up table")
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
    let postgres = test_support::migrated_by_prism3d().await;
    let prism3d_history = || {
        sqlx::query_scalar::<_, i64>("select count(*) from _sqlx_migrations")
            .fetch_one(&postgres.pool)
    };
    let before = prism3d_history().await.expect("prism3d history");
    let (listener, router) = filament_service::start(&settings(&postgres.url))
        .await
        .expect("start");
    assert!(table_exists(&postgres.pool, filament_service::MIGRATION_HISTORY).await);
    assert_eq!(prism3d_history().await.expect("prism3d history"), before);

    let address = listener.local_addr().expect("address");
    tokio::spawn(filament_service::serve(listener, router));
    let response = reqwest::get(format!("http://{address}/api/filament/health"))
        .await
        .expect("request");
    assert_eq!(response.status(), 200);
    assert_eq!(response.text().await.expect("body"), "ok");

    // With no catalog it still starts, and its catalog is empty.
    let overview: serde_json::Value =
        reqwest::get(format!("http://{address}/api/filament/catalog"))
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
async fn the_program_refuses_to_start_on_bad_settings_or_an_unusable_database() {
    let missing = filament_service::run(|_| None).await;
    assert_eq!(missing, Err("DATABASE_URL is required".to_string()));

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
            "DATABASE_URL" => Some("postgres://unused".to_string()),
            "PRISM3D_PUBLIC_URL" => url.map(str::to_string),
            _ => None,
        })
        .await;
        assert_eq!(refused, Err(public.to_string()), "{url:?}");
    }

    let bad_bind = filament_service::run(|name| match name {
        "DATABASE_URL" => Some("postgres://unused".to_string()),
        "PRISM3D_PUBLIC_URL" => Some("https://prism3d.example".to_string()),
        _ => Some("port 8080".to_string()),
    })
    .await;
    assert_eq!(
        bad_bind,
        Err("FILAMENT_BIND must be an ip:port address".to_string())
    );
    let unusable = filament_service::run(|name| match name {
        "DATABASE_URL" => Some("not a database url".to_string()),
        "PRISM3D_PUBLIC_URL" => Some("https://prism3d.example".to_string()),
        _ => None,
    })
    .await;
    let message = unusable.expect_err("refused");
    assert!(
        message.starts_with("database connection failed"),
        "{message}"
    );
}

#[test]
fn it_listens_on_port_8080_and_reads_the_baked_in_catalog_unless_told_otherwise() {
    let url = || Some("postgres://db".to_string());
    let default = Settings::from_lookup(|name| match name {
        "DATABASE_URL" => url(),
        "PRISM3D_PUBLIC_URL" => Some("https://prism3d.example/".to_string()),
        _ => None,
    })
    .expect("settings");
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
        "DATABASE_URL" => url(),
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

#[tokio::test]
async fn standalone_refuses_a_public_listener_before_opening_the_database() {
    let mut standalone = settings("postgres://unused");
    standalone.mode = Mode::Standalone;
    standalone.bind = "0.0.0.0:8080".parse().unwrap();
    assert_eq!(
        filament_service::start(&standalone).await.unwrap_err(),
        "standalone FILAMENT_BIND must be a loopback address"
    );
}

#[tokio::test]
async fn it_refuses_to_start_when_the_database_url_is_unusable() {
    let refused = filament_service::start(&settings("not a database url")).await;
    let message = refused.expect_err("refused");
    assert!(
        message.starts_with("database connection failed"),
        "{message}"
    );
}

#[tokio::test]
async fn it_refuses_to_start_when_its_port_is_taken() {
    let postgres = test_support::migrated_by_prism3d().await;
    let taken = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let mut busy = settings(&postgres.url);
    busy.bind = taken.local_addr().expect("address");
    let refused = filament_service::start(&busy).await;
    let message = refused.expect_err("refused");
    assert!(message.starts_with("bind failed"), "{message}");
}

#[tokio::test]
async fn it_refuses_to_start_until_prism3d_has_created_the_spool_tables() {
    let postgres = test_support::postgres().await;
    let refused = filament_service::start(&settings(&postgres.url)).await;
    assert_eq!(
        refused.expect_err("refused"),
        "the spool tables do not exist yet: prism3d creates them, so start it first"
    );
    assert!(!table_exists(&postgres.pool, filament_service::MIGRATION_HISTORY).await);
}

#[tokio::test]
async fn bundled_startup_refuses_a_standalone_database() {
    let postgres = test_support::postgres().await;
    filament_service::migrate_standalone(&postgres.pool)
        .await
        .expect("standalone database");
    let refused = filament_service::start(&settings(&postgres.url)).await;
    let message = refused.expect_err("must not serve standalone");
    assert!(
        message.starts_with("database migration failed"),
        "{message}"
    );
}

#[tokio::test]
async fn it_refuses_to_start_when_a_migration_fails() {
    let postgres = test_support::migrated_by_prism3d().await;
    // A history table that is not one: the migrator cannot read it, so nothing may start.
    assert_eq!(filament_service::MIGRATION_HISTORY, "_filament_migrations");
    sqlx::query("create table _filament_migrations (unexpected int)")
        .execute(&postgres.pool)
        .await
        .expect("create a broken history");
    let refused = filament_service::start(&settings(&postgres.url)).await;
    let message = refused.expect_err("refused");
    assert!(
        message.starts_with("database migration failed"),
        "{message}"
    );
}
