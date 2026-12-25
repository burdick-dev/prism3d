//! Only the disposable server crosses runtimes. Each fixture provisions its own bucket and client.

use std::fmt;
use std::sync::{Arc, Weak};
use std::time::Duration;

use testcontainers::bollard::models::ContainerInspectResponse;
use testcontainers::core::client::docker_client_instance;
use testcontainers::core::wait::HttpWaitStrategy;
use testcontainers::core::{IntoContainerPort, WaitFor};
use testcontainers::runners::AsyncRunner;
use testcontainers::{ContainerAsync, GenericImage, ImageExt};
use tokio::sync::{Mutex, OnceCell};

const IMAGE: &str = include_str!("../rustfs-image.txt");
const JOB: &str = "PRISM3D_TEST_RUSTFS";
const CONTROL: &str = "PRISM3D_TEST_RUSTFS_LABEL";
const LABEL: &str = "prism3d.test-rustfs";
// A local inspect should be quick even when several test binaries start together.
const INSPECT_TIMEOUT: Duration = Duration::from_secs(10);

/// A job-owned RustFS or a Testcontainer held until the last local fixture drops.
pub struct RustfsServer {
    _container: Option<ContainerAsync<GenericImage>>,
    identity: String,
    /// Loopback only, never a configured application endpoint.
    pub endpoint: String,
    /// Disposable access key, shared across this server's buckets.
    pub access: String,
    /// Disposable secret key for this server.
    pub secret: String,
}

impl fmt::Debug for RustfsServer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RustfsServer")
            .field("endpoint", &self.endpoint)
            .finish_non_exhaustive()
    }
}

impl RustfsServer {
    /// Borrows the wrapper's verified container or starts one for overlapping local fixtures.
    ///
    /// # Panics
    /// Fails the test if the setting is invalid, stale or Docker cannot provide the fixture.
    pub async fn shared() -> Arc<Self> {
        if let Some(setting) = std::env::var_os(JOB) {
            // Never retain a Docker client or an S3 connection pool from a test's Tokio runtime.
            static SERVER: OnceCell<Arc<RustfsServer>> = OnceCell::const_new();
            assert!(
                std::env::var_os(CONTROL).is_none(),
                "ambiguous RustFS owner"
            );
            return SERVER
                .get_or_init(|| async {
                    let server = tokio::time::timeout(INSPECT_TIMEOUT, borrow(setting.to_str()))
                        .await
                        .expect("timed out verifying disposable RustFS")
                        .expect("invalid or stale PRISM3D_TEST_RUSTFS");
                    Arc::new(server)
                })
                .await
                .clone();
        }
        static LOCAL: Mutex<Weak<RustfsServer>> = Mutex::const_new(Weak::new());
        let mut cache = LOCAL.lock().await;
        if let Some(server) = cache.upgrade() {
            return server;
        }
        let server = Arc::new(start().await);
        *cache = Arc::downgrade(&server);
        server
    }

    /// Lends the same server to a test subprocess. Keep the parent fixture alive until it exits.
    pub fn lend(&self, child: &mut std::process::Command) {
        child.env_remove(CONTROL).env(JOB, &self.identity);
    }
}

fn hex(value: &str, length: usize) -> bool {
    value.len() == length && value.bytes().all(|b| b.is_ascii_hexdigit())
}

async fn borrow(setting: Option<&str>) -> Option<RustfsServer> {
    let setting = setting?;
    let (id, nonce) = setting.split_once(':')?;
    if !hex(id, 64) || !hex(nonce, 32) {
        return None;
    }
    let docker = docker_client_instance().await.expect("local Docker client");
    let info = docker.inspect_container(id, None).await.ok()?;
    verified(info, id, nonce)
}

fn verified(info: ContainerInspectResponse, id: &str, nonce: &str) -> Option<RustfsServer> {
    let config = info.config?;
    if info.id.as_deref()? != id
        || !info.state?.running?
        || config.image.as_deref()? != IMAGE.trim()
        || config.labels?.get(LABEL)? != nonce
    {
        return None;
    }
    // Docker publishes Testcontainers on wildcard addresses by default. In either
    // mode use only loopback, and only the port of this exact running container.
    let ports = info.network_settings?.ports?;
    let binding = ports
        .get("9000/tcp")?
        .as_ref()?
        .iter()
        .find(|binding| matches!(binding.host_ip.as_deref(), Some("127.0.0.1" | "0.0.0.0")))?;
    let port = binding
        .host_port
        .as_ref()?
        .parse::<std::num::NonZeroU16>()
        .ok()?;
    let env = config.env?;
    let credential = |key: &str| {
        env.iter()
            .find_map(|pair| pair.strip_prefix(key))
            .filter(|value| hex(value, 32))
            .map(str::to_owned)
    };
    Some(RustfsServer {
        _container: None,
        identity: format!("{id}:{nonce}"),
        endpoint: format!("http://127.0.0.1:{port}"),
        access: credential("RUSTFS_ACCESS_KEY=")?,
        secret: credential("RUSTFS_SECRET_KEY=")?,
    })
}

async fn start() -> RustfsServer {
    let (image, tag) = IMAGE.trim().split_once(':').expect("pinned image and tag");
    let nonce = match std::env::var_os(CONTROL) {
        Some(label) => label
            .into_string()
            .ok()
            .filter(|s| hex(s, 32))
            .expect("invalid RustFS cleanup label"),
        None => super::one_time_password(),
    };
    let access = super::one_time_password();
    let secret = super::one_time_password();
    let container = GenericImage::new(image, tag)
        .with_exposed_port(9000.tcp())
        .with_wait_for(WaitFor::http(
            HttpWaitStrategy::new("/health/ready")
                .with_port(9000.tcp())
                .with_expected_status_code(200_u16),
        ))
        .with_label(LABEL, &nonce)
        .with_env_var("RUSTFS_ACCESS_KEY", &access)
        .with_env_var("RUSTFS_SECRET_KEY", &secret)
        .start()
        .await
        .expect("start disposable RustFS");
    let port = container
        .get_host_port_ipv4(9000)
        .await
        .expect("RustFS port");
    RustfsServer {
        identity: format!("{}:{nonce}", container.id()),
        _container: Some(container),
        endpoint: format!("http://127.0.0.1:{port}"),
        access,
        secret,
    }
}
