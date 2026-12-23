//! Helpers the workspace's integration tests share: a disposable Postgres, and the test filament
//! catalog. Only `[dev-dependencies]` use this crate.

mod bambu_tls;
mod catalog;

use std::collections::hash_map::RandomState;
use std::hash::BuildHasher;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Weak};
use std::time::Duration;

use sqlx::PgPool;
use testcontainers::ContainerAsync;
use testcontainers::GenericImage;
use testcontainers::ImageExt;
use testcontainers::core::IntoContainerPort;
use testcontainers::core::WaitFor;
use testcontainers::runners::AsyncRunner;
use tokio::sync::Mutex;

pub use bambu_tls::{LegacyLeaf, TestCa, bambu_ca};
pub use catalog::ROWS as CATALOG_ROWS;
pub use catalog::SCHEMA as CATALOG_SCHEMA;
pub use catalog::catalog;
pub use catalog::pack as pack_catalog;
pub use catalog::write as write_catalog;

/// An empty database on a disposable Postgres 17. Each caller migrates its own database.
pub struct Postgres {
    pub url: String,
    pub pool: PgPool,
    _server: Arc<Server>,
}

struct Server {
    _container: ContainerAsync<GenericImage>,
    port: u16,
    password: String,
}

impl Server {
    fn database_url(&self, database: &str) -> String {
        format!(
            "postgres://postgres:{}@127.0.0.1:{}/{database}",
            self.password, self.port
        )
    }
}

pub async fn postgres() -> Postgres {
    static NEXT_DATABASE: AtomicU64 = AtomicU64::new(0);
    let server = shared_server().await;
    let admin = connect_when_ready(&server.database_url("postgres"))
        .await
        .expect("the Postgres container accepts connections once it has restarted");
    // The identifier is a fixed prefix and digits, never input. All fixture databases leave with
    // the container.
    let name = format!("test_{}", NEXT_DATABASE.fetch_add(1, Ordering::Relaxed));
    sqlx::query(sqlx::AssertSqlSafe(format!("create database {name}")))
        .execute(&admin)
        .await
        .expect("create isolated test database");
    admin.close().await;
    let url = server.database_url(&name);
    let pool = PgPool::connect(&url)
        .await
        .expect("connect to test database");
    Postgres {
        url,
        pool,
        _server: server,
    }
}

async fn shared_server() -> Arc<Server> {
    // Only live fixtures own the container. The last one dropping triggers Testcontainers cleanup.
    static SERVER: Mutex<Weak<Server>> = Mutex::const_new(Weak::new());
    let mut cached = SERVER.lock().await;
    if let Some(server) = cached.upgrade() {
        return server;
    }
    let server = Arc::new(start_server().await);
    *cached = Arc::downgrade(&server);
    server
}

async fn start_server() -> Server {
    let password = one_time_password();
    let container = GenericImage::new("postgres", "17-alpine")
        .with_exposed_port(5432.tcp())
        .with_wait_for(WaitFor::message_on_stderr(
            "database system is ready to accept connections",
        ))
        .with_env_var("POSTGRES_PASSWORD", &password)
        .start()
        .await
        .expect("start disposable postgres");
    let port = container
        .get_host_port_ipv4(5432)
        .await
        .expect("postgres port");
    Server {
        _container: container,
        port,
        password,
    }
}

/// A disposable Host database for tests whose owners cannot depend on Host.
pub async fn host_database() -> Postgres {
    let postgres = postgres().await;
    sqlx::migrate!("../../host/service/migrations")
        .run(&postgres.pool)
        .await
        .expect("Host migrations");
    postgres
}

/// A disposable Machines database for tests without a Machines dependency.
pub async fn machines_database() -> Postgres {
    let postgres = postgres().await;
    sqlx::migrate!("../../apps/printers/service/migrations")
        .run(&postgres.pool)
        .await
        .expect("Machines migrations");
    postgres
}

/// A password made for one container, so no credential is written in source.
fn one_time_password() -> String {
    let state = RandomState::new();
    format!("{:016x}{:016x}", state.hash_one(1_u8), state.hash_one(2_u8))
}

/// Postgres logs "ready" once before its final restart, so the first connection can fail.
/// Gives the last refusal when twenty tries, a quarter of a second apart, all fail.
async fn connect_when_ready(url: &str) -> Result<PgPool, sqlx::Error> {
    connect_within(url, 20, Duration::from_millis(250)).await
}

/// The first of `tries` connections that is accepted, `pause` apart, or the last refusal.
async fn connect_within(url: &str, tries: u32, pause: Duration) -> Result<PgPool, sqlx::Error> {
    let mut connected = PgPool::connect(url).await;
    for _ in 1..tries {
        if connected.is_ok() {
            break;
        }
        tokio::time::sleep(pause).await;
        connected = PgPool::connect(url).await;
    }
    connected
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::connect_within;

    #[tokio::test]
    async fn an_address_that_is_never_accepted_gives_its_last_refusal_once_the_tries_run_out() {
        let refused = connect_within("not a database address", 3, Duration::from_millis(1))
            .await
            .expect_err("no server is named");
        assert!(
            matches!(refused, sqlx::Error::Configuration(_)),
            "{refused}"
        );
    }
}
