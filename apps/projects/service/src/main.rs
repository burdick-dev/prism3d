use std::process::ExitCode;

use tracing_subscriber::{Layer, filter, layer::SubscriberExt, util::SubscriberInitExt};

#[cfg(any(target_os = "linux", target_os = "macos"))]
mod release_storage;

#[cfg(any(target_os = "linux", target_os = "macos"))]
use project_service::Database;

fn main() -> ExitCode {
    let level = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
    tracing_subscriber::registry()
        // Dependencies can trace signed headers, request bodies, and service
        // error responses. Publish only diagnostics emitted by Projects.
        .with(
            tracing_subscriber::fmt::layer()
                .with_filter(filter::filter_fn(|meta| {
                    meta.target().starts_with("project_service")
                }))
                .with_filter(level),
        )
        .init();
    if let Err(error) = run_release() {
        tracing::error!("{error}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn run_release() -> Result<(), String> {
    Err("Projects managed Storage requires Linux or macOS".into())
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn bind_address(
    setting: Result<String, std::env::VarError>,
) -> Result<std::net::SocketAddr, &'static str> {
    setting
        .unwrap_or_else(|_| "127.0.0.1:8080".into())
        .parse()
        .map_err(|_parse_error| "PROJECT_BIND must be an ip:port address")
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn run_release() -> Result<(), String> {
    let directory =
        std::path::PathBuf::from(std::env::var_os("PROJECT_STORAGE_DATA_DIR").unwrap_or_default());
    let database = match std::env::var("DATABASE_URL") {
        Ok(url) => Database::postgres(url).map_err(|error| error.to_string())?,
        Err(std::env::VarError::NotPresent) => Database::Sqlite(directory.join("projects.sqlite3")),
        Err(std::env::VarError::NotUnicode(_)) => return Err("DATABASE_URL must be UTF-8".into()),
    };
    let bind = bind_address(std::env::var("PROJECT_BIND"))?;
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|error| format!("could not start Projects runtime: {error}"))?;
    let (config, _storage_lock) = runtime
        .block_on(release_storage::start(&directory, &database))
        .map_err(|error| error.to_string())?;
    let result = runtime.block_on(run(config, &database, bind));
    // Keep exclusive ownership until private staging and in-flight workers stop.
    drop(runtime);
    result
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
async fn run(
    config: project_service::Config,
    database: &Database,
    bind: std::net::SocketAddr,
) -> Result<(), String> {
    let (listener, router, staging) = project_service::start_database(database, bind, config)
        .await
        .map_err(|error| error.to_string())?;
    let (stop, stopping) = tokio::sync::oneshot::channel();
    let cleanup = staging.cleanup.clone();
    let cleanup = tokio::spawn(cleanup.run(project_service::Cleanup::START_DELAY, stopping));
    let (stop_tiering, stopping_tiering) = tokio::sync::oneshot::channel();
    let tiering = staging
        .tiering()
        .map(|worker| tokio::spawn(worker.run(stopping_tiering)));
    #[cfg(unix)]
    if let Some(directory) = std::env::var_os("PROJECT_STAGING_DIR").filter(|path| !path.is_empty())
    {
        let (socket, routes) = staging
            .bind(directory.as_ref())
            .await
            .map_err(|error| format!("could not open private staging socket: {error}"))?;
        // After bind, axum::serve handles accept errors internally and never returns.
        tokio::spawn(axum::serve(socket, routes).into_future());
    }
    #[cfg(not(unix))]
    drop(staging);
    // Register before announcing readiness. Docker stops the service with SIGTERM.
    #[cfg(unix)]
    let mut terminate = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        .map_err(|error| format!("could not listen for SIGTERM: {error}"))?;
    let shutdown = async move {
        #[cfg(unix)]
        terminate.recv().await;
        #[cfg(not(unix))]
        let _ = tokio::signal::ctrl_c().await;
    };
    tracing::info!(address = ?listener.local_addr(), "project service listening");
    axum::serve(listener, router)
        .with_graceful_shutdown(shutdown)
        .await
        .map_err(|error| format!("server failed: {error}"))?;
    drop(stop);
    drop(stop_tiering);
    if let Some(tiering) = tiering {
        tiering
            .await
            .map_err(|error| format!("Projects tiering worker failed: {error}"))?;
    }
    cleanup
        .await
        .expect("cleanup is never aborted and reports failures instead of panicking");
    Ok(())
}

#[cfg(all(test, any(target_os = "linux", target_os = "macos")))]
mod tests {
    use std::net::{Ipv4Addr, SocketAddr};

    #[test]
    fn an_unconfigured_listener_stays_on_loopback() {
        let address = super::bind_address(Err(std::env::VarError::NotPresent)).unwrap();
        assert_eq!(address, SocketAddr::from((Ipv4Addr::LOCALHOST, 8080)));
    }
}
