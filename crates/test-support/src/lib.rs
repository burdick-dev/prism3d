//! Helpers the workspace's integration tests share: a disposable Postgres, and the test filament
//! catalog. Only `[dev-dependencies]` use this crate.

mod catalog;
mod timing;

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

pub use catalog::ROWS as CATALOG_ROWS;
pub use catalog::SCHEMA as CATALOG_SCHEMA;
pub use catalog::catalog;
pub use catalog::pack as pack_catalog;
pub use catalog::write as write_catalog;
pub use timing::Timing;

/// An empty database on a disposable Postgres 17. Each caller migrates it.
pub struct Postgres {
    // Record fixture use before the container is torn down.
    _in_use: Timing,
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
    let shared = std::env::var_os("PRISM3D_TEST_SHARE_POSTGRES").is_some();
    let server = if shared {
        shared_server().await
    } else {
        Arc::new(start_server().await)
    };
    let readiness = Timing::start("connect_ready");
    let url = server.database_url("postgres");
    let pool = connect_when_ready(&url).await;
    drop(readiness);
    let (url, pool) = if shared {
        fresh_database(&server, pool).await
    } else {
        (url, pool)
    };
    Postgres {
        _in_use: Timing::start("fixture_in_use"),
        url,
        pool,
        _server: server,
    }
}

async fn shared_server() -> Arc<Server> {
    // Only live fixtures own the container. The last one dropping triggers Testcontainers cleanup.
    static SERVER: Mutex<Weak<Server>> = Mutex::const_new(Weak::new());
    let _acquire = Timing::start("shared_server_acquire");
    let mut cached = SERVER.lock().await;
    if let Some(server) = cached.upgrade() {
        return server;
    }
    let server = Arc::new(start_server().await);
    *cached = Arc::downgrade(&server);
    server
}

async fn fresh_database(server: &Server, admin: PgPool) -> (String, PgPool) {
    static NEXT_DATABASE: AtomicU64 = AtomicU64::new(0);
    let _create = Timing::start("create_database");
    // Generated identifier, never input. All fixture databases leave with their container.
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
    (url, pool)
}

async fn start_server() -> Server {
    let startup = Timing::start("container_start");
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
    drop(startup);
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

/// A Postgres that `prism3d` has migrated, as the filament service finds the shared database:
/// `prism3d`'s first migration created the tables the filament service's migrations change.
pub async fn migrated_by_prism3d() -> Postgres {
    let postgres = postgres().await;
    let _timing = Timing::start("prism3d_migrate");
    sqlx::migrate!("../prism3d/migrations")
        .run(&postgres.pool)
        .await
        .expect("prism3d migrations");
    postgres
}

/// A password made for one container, so no credential is written in source.
fn one_time_password() -> String {
    let state = RandomState::new();
    format!("{:016x}{:016x}", state.hash_one(1_u8), state.hash_one(2_u8))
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
