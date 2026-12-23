use std::sync::{Arc, Weak};

use testcontainers::core::wait::HttpWaitStrategy;
use testcontainers::core::{IntoContainerPort, WaitFor};
use testcontainers::runners::AsyncRunner;
use testcontainers::{ContainerAsync, GenericImage, ImageExt};
use tokio::sync::Mutex;
use uuid::Uuid;

pub struct Rustfs {
    _container: ContainerAsync<GenericImage>,
    pub endpoint: String,
    pub access: String,
    pub secret: String,
}

impl Rustfs {
    pub async fn shared() -> Arc<Self> {
        static SERVER: Mutex<Weak<Rustfs>> = Mutex::const_new(Weak::new());
        let mut cache = SERVER.lock().await;
        if let Some(server) = cache.upgrade() {
            return server;
        }
        let access = Uuid::new_v4().simple().to_string();
        let secret = Uuid::new_v4().simple().to_string();
        let container = GenericImage::new(
            "rustfs/rustfs",
            "1.0.7@sha256:69bd3c4d8d79b74723bfd68c9fbd9085155d4d4b44a5a136d87502f3075cc68c",
        )
        .with_exposed_port(9000.tcp())
        .with_wait_for(WaitFor::http(
            HttpWaitStrategy::new("/health/ready")
                .with_port(9000.tcp())
                .with_expected_status_code(200_u16),
        ))
        .with_env_var("RUSTFS_ACCESS_KEY", &access)
        .with_env_var("RUSTFS_SECRET_KEY", &secret)
        .start()
        .await
        .expect("start disposable RustFS");
        let port = container.get_host_port_ipv4(9000).await.unwrap();
        let server = Arc::new(Self {
            _container: container,
            endpoint: format!("http://127.0.0.1:{port}"),
            access,
            secret,
        });
        *cache = Arc::downgrade(&server);
        server
    }
}
