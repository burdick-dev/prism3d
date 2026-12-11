//! Helpers the workspace's integration tests share. Only `[dev-dependencies]` use this crate.

use std::time::Duration;

use sqlx::PgPool;
use testcontainers::ContainerAsync;
use testcontainers::GenericImage;
use testcontainers::ImageExt;
use testcontainers::core::IntoContainerPort;
use testcontainers::core::WaitFor;
use testcontainers::runners::AsyncRunner;

/// An empty Postgres 17 that is removed when this value is dropped. Each caller migrates it.
pub struct Postgres {
    _container: ContainerAsync<GenericImage>,
    pub url: String,
    pub pool: PgPool,
}

pub async fn postgres() -> Postgres {
    let container = GenericImage::new("postgres", "17-alpine")
        .with_exposed_port(5432.tcp())
        .with_wait_for(WaitFor::message_on_stderr(
            "database system is ready to accept connections",
        ))
        .with_env_var("POSTGRES_USER", "postgres")
        .with_env_var("POSTGRES_PASSWORD", "postgres")
        .with_env_var("POSTGRES_DB", "postgres")
        .start()
        .await
        .expect("start disposable postgres");
    let port = container
        .get_host_port_ipv4(5432)
        .await
        .expect("postgres port");
    let url = format!("postgres://postgres:postgres@127.0.0.1:{port}/postgres");
    let pool = connect_when_ready(&url).await;
    Postgres {
        _container: container,
        url,
        pool,
    }
}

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
