use std::process::ExitCode;

#[tokio::main]
async fn main() -> ExitCode {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();
    if let Err(message) = filament_service::run(|name| std::env::var(name).ok()).await {
        tracing::error!("{message}");
        return ExitCode::from(1);
    }
    ExitCode::SUCCESS
}
