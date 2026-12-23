use std::io::Write;
use std::process::ExitCode;

/// Writes a command's answer for the person or script that ran it.
fn answer(output: &str) -> Result<(), String> {
    writeln!(std::io::stdout().lock(), "{output}")
        .map_err(|error| format!("Cannot write the answer: {error}"))
}

#[tokio::main]
async fn main() -> ExitCode {
    use tracing_subscriber::prelude::*;
    tracing_subscriber::registry()
        // WebSocket trace frames include the Supervisor credential and Core's user list.
        .with(tracing_subscriber::filter::filter_fn(|metadata| {
            !metadata.target().starts_with("tungstenite")
                && !metadata.target().starts_with("tokio_tungstenite")
        }))
        .with(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .with(tracing_subscriber::fmt::layer())
        .init();
    // `filament-service check-catalog <folder>`: the image build checks the catalog it bundles.
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let [command, folder] = args.as_slice()
        && command == "check-catalog"
    {
        return match filament_service::check_catalog(std::path::Path::new(folder)) {
            Ok(summary) => {
                tracing::info!("{summary}");
                ExitCode::SUCCESS
            }
            Err(message) => {
                tracing::error!("{message}");
                ExitCode::from(1)
            }
        };
    }
    let lookup = |name: &str| std::env::var(name).ok();
    let result = if args.is_empty() {
        filament_service::run(lookup)
            .await
            .map_err(|error| error.to_string())
    } else {
        filament_service::permissions_command(&args, lookup)
            .await
            .and_then(|output| answer(&output))
    };
    if let Err(message) = result {
        tracing::error!("{message}");
        return ExitCode::from(1);
    }
    ExitCode::SUCCESS
}
