//! Shared by the integration tests: a disposable Postgres, and the app served on a free port.
//! Each test file uses only part of this, so unused items are expected.
#![allow(dead_code)]

use std::sync::Arc;
use std::time::Duration;

use prism3d::AppState;
use prism3d::Sessions;
use sqlx::PgPool;

pub const SESSION_KEY: &[u8; 32] = b"0123456789abcdef0123456789abcdef";

/// A migrated Postgres that is removed when this value is dropped.
pub struct Database {
    _postgres: test_support::Postgres,
    pub pool: PgPool,
}

pub async fn database() -> Database {
    let postgres = test_support::postgres().await;
    let _timing = test_support::Timing::start("prism3d_migrate");
    prism3d::migrate(&postgres.pool).await.expect("migrate");
    Database {
        pool: postgres.pool.clone(),
        _postgres: postgres,
    }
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
    /// Serves the workshop at its bare IP address, where browsers offer no passkeys.
    pub bare_address: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            sessions: Sessions::new(Duration::from_millis(50)),
            workshop_index: None,
            web_root: std::path::PathBuf::from("web/dist"),
            filaments: Arc::default(),
            cameras: prism3d::Cameras::new(Duration::from_millis(50)),
            bare_address: false,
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
    let sessions = options.sessions.seeing(options.cameras.clone());
    let changes =
        prism3d::Changes::start(pool.clone(), options.filaments.clone(), sessions.clone())
            .await
            .expect("listen for printer changes");
    let state = AppState {
        pool: pool.clone(),
        session_key: Arc::new(SESSION_KEY.to_vec()),
        // Browsers offer passkeys at localhost, never at a bare IP address.
        public_url: if options.bare_address {
            url.clone()
        } else {
            url.replace("127.0.0.1", "localhost")
        },
        http: reqwest::Client::new(),
        sessions,
        workshop_index: options.workshop_index,
        web_root: options.web_root,
        filaments: options.filaments,
        cameras: options.cameras,
        changes,
    };
    let router = prism3d::router(state.clone());
    tokio::spawn(async move { axum::serve(listener, router).await.expect("serve") });
    App { url, state }
}

/// A session cookie for a new profile signed in with `provider`, as the callback would set it.
pub async fn session_cookie(pool: &sqlx::PgPool, provider: uuid::Uuid) -> String {
    let profile = uuid::Uuid::new_v4();
    sqlx::query("insert into profiles (id, name) values ($1, 'Ada')")
        .bind(profile)
        .execute(pool)
        .await
        .expect("profile");
    format!(
        "prism3d_session={}",
        prism3d::session_cookie(SESSION_KEY, provider, profile)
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
