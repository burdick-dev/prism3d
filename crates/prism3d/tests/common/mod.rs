//! Shared by the integration tests: a disposable Postgres, and the app served on a free port.
//! Each test file uses only part of this, so unused items are expected.
#![allow(dead_code)]

use std::sync::Arc;
use std::time::Duration;

use prism3d::AppState;
use prism3d::Sessions;
use sqlx::PgPool;
use testcontainers::ContainerAsync;
use testcontainers::GenericImage;
use testcontainers::ImageExt;
use testcontainers::core::IntoContainerPort;
use testcontainers::core::WaitFor;
use testcontainers::runners::AsyncRunner;

/// Test clients and servers in one test binary must agree on the session key.
pub fn session_key() -> &'static [u8; 32] {
    static KEY: std::sync::OnceLock<[u8; 32]> = std::sync::OnceLock::new();
    KEY.get_or_init(|| {
        let mut key = [0; 32];
        getrandom::fill(&mut key).expect("generate a disposable session key");
        key
    })
}

/// A migrated Postgres that is removed when this value is dropped.
pub struct Database {
    _container: ContainerAsync<GenericImage>,
    pub pool: PgPool,
}

pub async fn database() -> Database {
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
    let pool = connect_when_ready(&format!(
        "postgres://postgres:postgres@127.0.0.1:{port}/postgres"
    ))
    .await;
    prism3d::migrate(&pool).await.expect("migrate");
    Database {
        _container: container,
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

/// The app, served on a free local port.
pub struct App {
    pub url: String,
    pub state: AppState,
}

pub struct Options {
    pub sessions: Sessions,
    pub workshop_index: Option<String>,
    pub web_root: std::path::PathBuf,
    pub filaments: Arc<prism3d::Catalog>,
    pub cameras: prism3d::Cameras,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            sessions: Sessions::new(Duration::from_millis(50)),
            workshop_index: None,
            web_root: std::path::PathBuf::from("web/dist"),
            filaments: Arc::default(),
            cameras: prism3d::Cameras::new(Duration::from_millis(50)),
        }
    }
}

pub async fn serve(pool: &PgPool) -> App {
    serve_with(pool, Options::default()).await
}

pub async fn serve_with(pool: &PgPool, options: Options) -> App {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind app");
    let url = format!(
        "http://127.0.0.1:{}",
        listener.local_addr().expect("addr").port()
    );
    let state = AppState {
        pool: pool.clone(),
        session_key: Arc::new(session_key().to_vec()),
        public_url: url.clone(),
        http: reqwest::Client::new(),
        sessions: options.sessions.seeing(options.cameras.clone()),
        workshop_index: options.workshop_index,
        web_root: options.web_root,
        filaments: options.filaments,
        cameras: options.cameras,
    };
    let router = prism3d::router(state.clone());
    tokio::spawn(async move { axum::serve(listener, router).await.expect("serve") });
    App { url, state }
}

/// A session cookie for `provider`, as the callback would set it.
pub fn session_cookie(provider: uuid::Uuid) -> String {
    format!(
        "prism3d_session={}",
        prism3d::session_cookie(session_key(), provider, "user", "Ada")
    )
}

/// A client that reports redirects instead of following them.
pub fn client() -> reqwest::Client {
    reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .expect("client")
}

/// Serves `router` on a free local port and returns its base URL.
pub async fn serve_fake(router: axum::Router) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind fake");
    let url = format!("127.0.0.1:{}", listener.local_addr().expect("addr").port());
    tokio::spawn(async move { axum::serve(listener, router).await.expect("serve fake") });
    url
}
