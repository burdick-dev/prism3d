//! The filament service against a disposable Postgres.

use filament_service::Settings;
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
        database_url: database_url.to_string(),
        bind: "127.0.0.1:0".parse().expect("address"),
    }
}

#[tokio::test]
async fn it_migrates_into_its_own_history_and_then_answers_through_the_proxied_path() {
    let postgres = test_support::postgres().await;
    let (listener, router) = filament_service::start(&settings(&postgres.url))
        .await
        .expect("start");
    assert!(table_exists(&postgres.pool, filament_service::MIGRATION_HISTORY).await);
    assert!(!table_exists(&postgres.pool, "_sqlx_migrations").await);

    let address = listener.local_addr().expect("address");
    tokio::spawn(async move { axum::serve(listener, router).await.expect("serve") });
    let response = reqwest::get(format!("http://{address}/api/filament/health"))
        .await
        .expect("request");
    assert_eq!(response.status(), 200);
    assert_eq!(response.text().await.expect("body"), "ok");

    // A restart finds nothing left to apply.
    filament_service::migrate(&postgres.pool)
        .await
        .expect("migrate again");
}

#[tokio::test]
async fn it_refuses_to_start_without_a_database_url_or_with_a_bad_bind_address() {
    let missing = filament_service::run(|_| None).await;
    assert_eq!(missing, Err("DATABASE_URL is required".to_string()));

    let bad_bind = filament_service::run(|name| match name {
        "DATABASE_URL" => Some("postgres://unused".to_string()),
        _ => Some("port 8080".to_string()),
    })
    .await;
    assert_eq!(
        bad_bind,
        Err("FILAMENT_BIND must be an ip:port address".to_string())
    );
}

#[test]
fn it_listens_on_port_8080_unless_told_otherwise() {
    let url = || Some("postgres://db".to_string());
    let default = Settings::from_lookup(|name| (name == "DATABASE_URL").then(url).flatten());
    assert_eq!(default.expect("settings").bind.to_string(), "0.0.0.0:8080");
    let chosen = Settings::from_lookup(|name| match name {
        "DATABASE_URL" => url(),
        _ => Some("127.0.0.1:9000".to_string()),
    });
    assert_eq!(chosen.expect("settings").bind.to_string(), "127.0.0.1:9000");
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
    let postgres = test_support::postgres().await;
    let taken = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let mut busy = settings(&postgres.url);
    busy.bind = taken.local_addr().expect("address");
    let refused = filament_service::start(&busy).await;
    let message = refused.expect_err("refused");
    assert!(message.starts_with("bind failed"), "{message}");
}
