use std::env;
use std::net::SocketAddr;
use std::process::ExitCode;

#[tokio::main]
async fn main() -> ExitCode {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();
    match run().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            tracing::error!("{message}");
            ExitCode::from(1)
        }
    }
}

/// Migrates, then serves. The port is for the proxy only and is never published (ADR 0015).
async fn run() -> Result<(), String> {
    let database_url = env::var("DATABASE_URL").map_err(|_| "DATABASE_URL is required")?;
    let bind = match env::var("FILAMENT_BIND") {
        Ok(value) => value
            .parse::<SocketAddr>()
            .map_err(|_| "FILAMENT_BIND must be an ip:port address")?,
        Err(_) => SocketAddr::from(([0, 0, 0, 0], 8080)),
    };
    let pool = sqlx::PgPool::connect(&database_url)
        .await
        .map_err(|error| format!("database connection failed: {error}"))?;
    filament_service::migrate(&pool)
        .await
        .map_err(|error| format!("database migration failed: {error}"))?;
    let listener = tokio::net::TcpListener::bind(bind)
        .await
        .map_err(|error| format!("bind failed: {error}"))?;
    axum::serve(listener, filament_service::router(pool))
        .await
        .map_err(|error| format!("server failed: {error}"))
}
