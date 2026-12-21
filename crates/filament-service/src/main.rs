use std::process::ExitCode;

#[tokio::main]
async fn main() -> ExitCode {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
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
        filament_service::run(lookup).await
    } else {
        filament_service::permissions_command(&args, lookup)
            .await
            .map(|output| println!("{output}"))
    };
    if let Err(message) = result {
        tracing::error!("{message}");
        return ExitCode::from(1);
    }
    ExitCode::SUCCESS
}
