use std::process::ExitCode;

use tracing_subscriber::{Layer, filter, layer::SubscriberExt, util::SubscriberInitExt};

#[tokio::main]
async fn main() -> ExitCode {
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
    if let Err(error) = run().await {
        tracing::error!("{error}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

async fn run() -> Result<(), String> {
    let database_url =
        std::env::var("DATABASE_URL").map_err(|_var_error| "DATABASE_URL is required")?;
    let bind = std::env::var("PROJECT_BIND")
        .unwrap_or_else(|_| "127.0.0.1:8080".into())
        .parse()
        .map_err(|_parse_error| "PROJECT_BIND must be an ip:port address")?;
    let config = project_service::Config::from_lookup(|name| std::env::var(name).ok())?;
    let (listener, router, staging) =
        project_service::start_with_staging(&database_url, bind, config)
            .await
            .map_err(|error| error.to_string())?;
    let (stop, stopping) = tokio::sync::oneshot::channel();
    let cleanup = staging.cleanup.clone();
    let cleanup = tokio::spawn(cleanup.run(project_service::Cleanup::START_DELAY, stopping));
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
    cleanup
        .await
        .expect("cleanup is never aborted and reports failures instead of panicking");
    Ok(())
}
