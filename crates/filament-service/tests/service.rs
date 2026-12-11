//! The filament service against a disposable Postgres.

use std::time::Duration;

use sqlx::PgPool;
use testcontainers::GenericImage;
use testcontainers::ImageExt;
use testcontainers::core::IntoContainerPort;
use testcontainers::core::WaitFor;
use testcontainers::runners::AsyncRunner;

/// Postgres logs "ready" once before its final restart, so the first connection can fail.
async fn connect_when_ready(url: &str) -> PgPool {
    let mut last_error = None;
    for _ in 0..20 {
        match PgPool::connect(url).await {
            Ok(pool) => return pool,
            Err(error) => {
                last_error = Some(error);
                tokio::time::sleep(Duration::from_millis(250)).await;
            }
        }
    }
    panic!("postgres did not accept connections: {last_error:?}");
}

async fn table_exists(pool: &PgPool, name: &str) -> bool {
    sqlx::query_scalar::<_, bool>("select to_regclass($1) is not null")
        .bind(name)
        .fetch_one(pool)
        .await
        .expect("look up table")
}

#[tokio::test]
async fn migrations_are_recorded_in_the_services_own_history() {
    let container = GenericImage::new("postgres", "17-alpine")
        .with_exposed_port(5432.tcp())
        .with_wait_for(WaitFor::message_on_stderr(
            "database system is ready to accept connections",
        ))
        .with_env_var("POSTGRES_HOST_AUTH_METHOD", "trust")
        .start()
        .await
        .expect("start disposable postgres");
    let port = container.get_host_port_ipv4(5432).await.expect("port");
    let pool = connect_when_ready(&format!("postgres://postgres@127.0.0.1:{port}/postgres")).await;

    filament_service::migrate(&pool).await.expect("migrate");
    filament_service::migrate(&pool)
        .await
        .expect("migrate again");

    assert!(table_exists(&pool, filament_service::MIGRATION_HISTORY).await);
    assert!(!table_exists(&pool, "_sqlx_migrations").await);
}

#[tokio::test]
async fn the_health_check_answers_under_the_proxied_path() {
    let pool = PgPool::connect_lazy("postgres://unused@127.0.0.1/unused").expect("lazy pool");
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let address = listener.local_addr().expect("address");
    let router = filament_service::router(pool);
    tokio::spawn(async move { axum::serve(listener, router).await.expect("serve") });

    let response = reqwest::get(format!("http://{address}/api/filament/health"))
        .await
        .expect("request");
    assert_eq!(response.status(), 200);
    assert_eq!(response.text().await.expect("body"), "ok");
}
