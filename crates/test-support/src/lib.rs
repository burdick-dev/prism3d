//! Disposable PostgreSQL and RustFS, test catalogs and fixtures for integration tests.
//! Only `[dev-dependencies]` use this crate.

mod bambu_tls;
mod catalog;
mod host;
mod retired;
mod rustfs;

use std::collections::hash_map::RandomState;
use std::hash::BuildHasher;
use std::sync::{Arc, Weak};
use std::time::Duration;

use sha2::{Digest, Sha256};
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
pub use host::{HostDatabase, host_database};
pub use rustfs::RustfsServer;

/// An empty database on a disposable Postgres 17. Each caller migrates its own database.
pub struct Postgres {
    pub url: String,
    pub pool: PgPool,
    _retire: Option<retired::Database>,
    _server: Arc<Server>,
}

struct Server {
    owner: Owner,
    port: u16,
    password: String,
}

enum Owner {
    Job(retired::Queue),
    Fixtures {
        _container: Box<ContainerAsync<GenericImage>>,
    },
}

impl Server {
    // A URL (including an application's DATABASE_URL) is never a fixture setting.
    fn job(setting: &str) -> Option<Self> {
        let (port, password) = setting.split_once(':')?;
        let port = port.parse::<u16>().ok()?;
        (port != 0 && password.len() == 32 && password.bytes().all(|b| b.is_ascii_hexdigit())).then(
            || Self {
                owner: Owner::Job(retired::Queue::new(password, port)),
                port,
                password: password.to_owned(),
            },
        )
    }

    fn database_url(&self, database: &str) -> String {
        format!(
            "postgres://postgres:{}@127.0.0.1:{}/{database}",
            self.password, self.port
        )
    }

    async fn admin(&self) -> (PgPool, Option<&retired::Queue>) {
        let endpoint = self.database_url("postgres");
        match &self.owner {
            Owner::Fixtures { .. } => {
                let pool = connect_when_ready(&endpoint)
                    .await
                    .expect("connect to disposable Postgres");
                (pool, None)
            }
            Owner::Job(queue) => {
                // Check the private job directory *before* contacting even a loopback port.
                queue.verify().await;
                let pool = PgPool::connect(&endpoint)
                    .await
                    .expect("connect to PRISM3D_TEST_POSTGRES");
                (pool, Some(queue))
            }
        }
    }
}

fn cluster(password: &str) -> String {
    let digest: String = Sha256::digest(password)[..16]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    format!("prism3d_{digest}")
}

/// Creates an empty, private database. The caller applies its normal migrations.
///
/// # Panics
/// Fails the test if the disposable server cannot be started or verified.
pub async fn postgres() -> Postgres {
    allocate(None).await
}

/// Only the opt-in #790 disposable runner prepares these three closed sources.
#[derive(Debug, Clone, Copy)]
pub enum Baseline {
    Host,
    Machines,
    Filament,
}

/// Keep real application startup, including its SQLx history check, on both arms.
pub async fn inventory_fixture() -> Postgres {
    allocate(candidate(Baseline::Filament)).await
}

fn candidate(owner: Baseline) -> Option<Baseline> {
    std::env::var_os("P790_CLONE").map(|_| owner)
}

fn elapsed(event: &str, start: std::time::Instant) {
    use std::io::Write;
    // Separate descriptor from the case/result stream; no SQL, identifiers or URLs.
    if std::env::var_os("P790_LANE").is_some() {
        writeln!(
            std::io::stderr().lock(),
            "p790 {event} {}",
            start.elapsed().as_micros()
        )
        .expect("write benchmark timing");
    }
}

async fn allocate(source: Option<Baseline>) -> Postgres {
    // SQLx honours PGHOSTADDR even when the URL already names a host.
    assert!(
        std::env::var_os("PGHOSTADDR").is_none(),
        "unset PGHOSTADDR for disposable Postgres"
    );
    let server = shared_server().await;
    let (admin, queue) = server.admin().await;
    let mut connection = admin.acquire().await.expect("fixture admin connection");
    let actual: String = sqlx::query_scalar("show cluster_name")
        .fetch_one(&mut *connection)
        .await
        .expect("identify disposable Postgres");
    assert!(
        actual == cluster(&server.password),
        "not the disposable Postgres server"
    );
    // Only locally generated hex, never a caller-supplied identifier.
    let name = format!("test_{}", one_time_password());
    if let Some(queue) = queue {
        queue.reclaim(&mut connection).await;
    }
    let (event, statement) = match source {
        Some(owner) => {
            assert!(queue.is_some(), "templates require a disposable job server");
            (
                "clone",
                format!("create database {name} template bench_{owner:?}"),
            )
        }
        None => ("create", format!("create database {name}")),
    };
    let start = std::time::Instant::now();
    sqlx::query(sqlx::AssertSqlSafe(statement))
        .execute(&mut *connection)
        .await
        .expect("create isolated test database");
    elapsed(event, start);
    let retire = queue.map(|queue| queue.retire_on_drop(&name));
    drop(connection);
    admin.close().await;
    let url = server.database_url(&name);
    let pool = PgPool::connect(&url)
        .await
        .expect("connect to test database");
    Postgres {
        url,
        pool,
        _retire: retire,
        _server: server,
    }
}

async fn shared_server() -> Arc<Server> {
    if let Some(setting) = std::env::var_os("PRISM3D_TEST_POSTGRES") {
        let server = setting
            .to_str()
            .and_then(Server::job)
            .expect("invalid PRISM3D_TEST_POSTGRES");
        return Arc::new(server);
    }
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
    let image = GenericImage::new("postgres", "17-alpine")
        .with_exposed_port(5432.tcp())
        .with_wait_for(WaitFor::message_on_stderr(
            "database system is ready to accept connections",
        ))
        .with_cmd([
            "-c".to_owned(),
            format!("cluster_name={}", cluster(&password)),
        ])
        .with_env_var("POSTGRES_PASSWORD", &password);
    // The unwrapped CI control can still remove its Testcontainer if a signal prevents Drop.
    let image = match std::env::var("PRISM3D_TEST_POSTGRES_LABEL") {
        Ok(nonce) => image.with_label("prism3d.test-postgres", nonce),
        Err(_) => image,
    };
    let container = image.start().await.expect("start disposable postgres");
    let port = container
        .get_host_port_ipv4(5432)
        .await
        .expect("postgres port");
    Server {
        owner: Owner::Fixtures {
            _container: Box::new(container),
        },
        port,
        password,
    }
}

/// A disposable Machines database for tests without a Machines dependency.
pub async fn machines_database() -> Postgres {
    if let Some(owner) = candidate(Baseline::Machines) {
        return allocate(Some(owner)).await;
    }
    let postgres = postgres().await;
    let start = std::time::Instant::now();
    sqlx::migrate!("../../apps/printers/service/migrations/postgres")
        .run(&postgres.pool)
        .await
        .expect("Machines migrations");
    elapsed("machines_migrate", start);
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

    use super::{Server, connect_within};

    #[test]
    fn a_job_never_accepts_a_database_url_or_partial_configuration() {
        let password = "0123456789abcdef0123456789abcdef";
        for value in [
            String::new(),
            "postgres://localhost/workshop".into(),
            "5432:".into(),
            format!("0:{password}"),
            format!("5432:{password}:/tmp"),
            format!("65432:{password}:relative"),
            "5432:abc".into(),
            "5432:0123456789abcdef0123456789abcde@".into(),
        ] {
            assert!(Server::job(&value).is_none());
        }
    }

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
