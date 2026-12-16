//! Project service startup and routing.

mod config;
mod discover;

use std::net::SocketAddr;

use axum::Router;
use axum::extract::FromRequestParts;
use axum::http::StatusCode;
use axum::http::request::Parts;
use axum::routing::get;
use sqlx::PgPool;
use tokio::net::TcpListener;
use tower_http::services::ServeDir;
use tower_http::services::ServeFile;
use uuid::Uuid;

pub use config::Config;

/// Connects and migrates before binding a socket. Projects does not need the
/// workshop's tables or any other service in order to start.
pub async fn start(database_url: &str, bind: SocketAddr) -> Result<(TcpListener, Router), String> {
    start_configured(database_url, bind, Config::default()).await
}

pub async fn start_configured(
    database_url: &str,
    bind: SocketAddr,
    config: Config,
) -> Result<(TcpListener, Router), String> {
    let pool = PgPool::connect(database_url)
        .await
        .map_err(|error| format!("database connection failed: {error}"))?;
    migrate(&pool)
        .await
        .map_err(|error| format!("database migration failed: {error}"))?;

    let mut router = Router::new()
        .route("/health", get(|| async { "ok" }))
        .route("/api/projects/health", get(project_health));
    if let Some(root) = &config.web_root {
        let index = ServeFile::new(root.join("index.html"));
        router = router
            .route_service("/projects", index.clone())
            .route_service("/projects/", index.clone())
            .route_service("/projects/discover", index.clone())
            .route_service("/projects/library", index)
            .nest_service("/projects/assets", ServeDir::new(root.join("assets")));
    }
    let router = router.merge(discover::routes(pool, config)?);
    let listener = TcpListener::bind(bind)
        .await
        .map_err(|error| format!("bind failed: {error}"))?;
    Ok((listener, router))
}

async fn migrate(pool: &PgPool) -> Result<(), sqlx::migrate::MigrateError> {
    let mut migrator = sqlx::migrate!();
    migrator.dangerous_set_table_name("_project_migrations");
    migrator.run(pool).await
}

async fn project_health(_: Profile) -> &'static str {
    "ok"
}

/// The private listener is reachable through the trusted proxy. It receives
/// the profile from the session check, never the browser's cookie or header.
#[derive(Clone, Copy)]
struct Profile(Uuid);

impl<S: Send + Sync> FromRequestParts<S> for Profile {
    type Rejection = StatusCode;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Self::Rejection> {
        let mut profiles = parts.headers.get_all("X-Prism3D-Profile").iter();
        let profile = profiles
            .next()
            .and_then(|value| value.to_str().ok())
            .and_then(|value| Uuid::parse_str(value).ok())
            .ok_or(StatusCode::UNAUTHORIZED)?;
        if profiles.next().is_some() {
            return Err(StatusCode::UNAUTHORIZED);
        }
        Ok(Self(profile))
    }
}
