//! Project service startup and its health routes.

use std::net::SocketAddr;

use axum::Router;
use axum::http::HeaderMap;
use axum::http::StatusCode;
use axum::routing::get;
use sqlx::PgPool;
use tokio::net::TcpListener;
use uuid::Uuid;

/// Connects and migrates before binding a socket. Projects does not need the
/// workshop's tables or any other service in order to start.
pub async fn start(database_url: &str, bind: SocketAddr) -> Result<(TcpListener, Router), String> {
    let pool = PgPool::connect(database_url)
        .await
        .map_err(|error| format!("database connection failed: {error}"))?;
    let mut migrator = sqlx::migrate!();
    migrator.dangerous_set_table_name("_project_migrations");
    migrator
        .run(&pool)
        .await
        .map_err(|error| format!("database migration failed: {error}"))?;

    let listener = TcpListener::bind(bind)
        .await
        .map_err(|error| format!("bind failed: {error}"))?;
    let router = Router::new()
        .route("/health", get(|| async { "ok" }))
        .route("/api/projects/health", get(project_health));
    Ok((listener, router))
}

pub async fn serve(listener: TcpListener, router: Router) -> Result<(), std::io::Error> {
    tracing::info!(address = ?listener.local_addr(), "project service listening");
    axum::serve(listener, router).await
}

/// The private listener is reachable through the trusted proxy. It receives
/// the profile from the session check, never the browser's cookie or header.
async fn project_health(headers: HeaderMap) -> Result<&'static str, StatusCode> {
    let mut profiles = headers.get_all("X-Prism3D-Profile").iter();
    let profile = profiles
        .next()
        .and_then(|value| value.to_str().ok())
        .and_then(|value| Uuid::parse_str(value).ok());
    if profile.is_none() || profiles.next().is_some() {
        return Err(StatusCode::UNAUTHORIZED);
    }
    Ok("ok")
}
