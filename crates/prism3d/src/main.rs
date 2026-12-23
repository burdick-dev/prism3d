use std::env;
use std::future::IntoFuture;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use printer_service::{Equipment, Runtime};
use prism3d::{AppState, HomeAssistantMonitor};
use prism3d_host::{BundleConfig, LocalIdentity, StartupError};
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

#[derive(Debug, thiserror::Error)]
enum RunError {
    #[error("Home Assistant settings could not be loaded")]
    HomeAssistantSettings,
    #[error("{0}")]
    Other(String),
}

impl From<String> for RunError {
    fn from(message: String) -> Self {
        Self::Other(message)
    }
}

#[tokio::main]
async fn main() -> ExitCode {
    tracing_subscriber::registry()
        .with(tracing_subscriber::filter::filter_fn(
            prism3d::safe_log_target,
        ))
        .with(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .with(tracing_subscriber::fmt::layer())
        .init();
    let args: Vec<_> = env::args().skip(1).collect();
    let result = match args.as_slice() {
        [] => run().await,
        [command] if command == "migrate" => migration_command().await.map_err(RunError::Other),
        _ => permissions_command(&args).await.map_err(RunError::Other),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error @ RunError::HomeAssistantSettings) => {
            tracing::error!(code = %"home_assistant_settings_unavailable", "{error}");
            ExitCode::from(1)
        }
        Err(message) => {
            tracing::error!("{message}");
            ExitCode::from(1)
        }
    }
}

/// Where the image puts the filament catalog it builds; `PRISM3D_FILAMENTS` overrides it.
const DEFAULT_FILAMENTS: &str = "/usr/share/prism3d/filaments.json";
const SHUTDOWN_DRAIN: Duration = Duration::from_secs(1);

/// Migrates, resumes printer sessions, then serves.
async fn run() -> Result<(), RunError> {
    let config = BundleConfig::from_env().map_err(host_diagnostic)?;
    let pool = migrate_workshop(&config.database_url).await?;
    // Set only after the old settings key is lost for good: keys it sealed are then forgotten.
    let replace = env::var("PRISM3D_SETTINGS_KEY_REPLACE").is_ok_and(|value| value == "true");
    let settings_key = prism3d::checked_settings_key(&pool, config.settings_key, replace)
        .await
        .map_err(|error| format!("checking the settings key failed: {error}"))?;
    // The first person to sign in enters this code to make the first profile (ADR 0004). It is
    // printed for whoever runs the deployment, and works only while no profile exists.
    if let Some(code) = config
        .identity
        .prepare(&pool)
        .await
        .map_err(host_diagnostic)?
    {
        tracing::warn!("No one has signed in yet. Setup code: {code}");
    }
    let web_root = prism3d::web_root();
    let host = config
        .identity
        .into_host(pool.clone(), &web_root)
        .map_err(host_diagnostic)?;
    let identity = Arc::new(LocalIdentity::new(host.clone()));
    let printer = initialize_printers(&pool, &identity).await?;
    let home_assistant = HomeAssistantMonitor::start(&pool)
        .await
        .map_err(|_load_error| RunError::HomeAssistantSettings)?;
    let settings_key = settings_key.map(Arc::new);
    let settings = prism3d_host::settings_routes(
        &host,
        settings_key.clone(),
        prism3d::AiReach::default(),
        home_assistant,
    );
    let state = AppState {
        pool,
        printer,
        identity,
        public_url: host.public_url.clone(),
        settings_key,
        prusa: prism3d::prusa::Connector::default(),
    };
    state
        .printer
        .resume()
        .await
        .map_err(|error| format!("printer sessions failed to resume: {error}"))?;
    let listener = tokio::net::TcpListener::bind(config.bind)
        .await
        .map_err(|error| format!("bind failed: {error}"))?;
    let worker = state.printer.clone();
    tokio::spawn(async move { worker.run_timelapses().await });
    serve(listener, prism3d::router(host, &web_root, settings, state))
        .await
        .map_err(RunError::Other)
}

async fn initialize_printers(
    pool: &sqlx::PgPool,
    identity: &Arc<LocalIdentity>,
) -> Result<Runtime, String> {
    let catalog = env::var("PRISM3D_FILAMENTS").unwrap_or_else(|_| DEFAULT_FILAMENTS.to_string());
    let usb = env::var("PRISM3D_USB_CAMERAS").unwrap_or_default();
    let equipment = Equipment::configured(std::path::Path::new(&catalog), &usb)?;
    // Same timeout as before, without borrowing the Host client's state.
    let http = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .build()
        .map_err(|error| format!("http client failed: {error}"))?;
    let ports = prism3d::printer_ports(pool.clone(), http, identity.clone());
    Runtime::initialize(ports, equipment)
        .await
        .map_err(|error| format!("listening for printer changes failed: {error}"))
}

/// One-shot shared-schema bootstrap. No sign-in, equipment or HTTP listener.
async fn migration_command() -> Result<(), String> {
    let database_url = env::var("DATABASE_URL").map_err(|_not_set| "DATABASE_URL is required")?;
    migrate_workshop(&database_url).await?.close().await;
    Ok(())
}

async fn migrate_workshop(database_url: &str) -> Result<sqlx::PgPool, String> {
    let pool = sqlx::PgPool::connect(database_url)
        .await
        .map_err(|error| format!("database connection failed: {error}"))?;
    prism3d::migrate(&pool)
        .await
        .map_err(|error| format!("database migration failed: {error}"))?;
    Ok(pool)
}

fn host_diagnostic(error: StartupError) -> String {
    error.to_string()
}

/// Writes a command's answer to standard output, which is what the person who ran it reads.
/// The service's own messages go to the log instead.
fn answer(line: &str) -> Result<(), String> {
    use std::io::Write;
    writeln!(std::io::stdout().lock(), "{line}")
        .map_err(|error| format!("Cannot write the answer: {error}"))
}

/// Deployment-only operations use the migrated workshop database, not the
/// web listener. Never resume printers or emit a recovery code in server logs.
async fn permissions_command(args: &[String]) -> Result<(), String> {
    use prism3d::permissions;
    let url = env::var("DATABASE_URL").map_err(|_not_set| "DATABASE_URL is required")?;
    let pool = sqlx::PgPool::connect(&url)
        .await
        .or(Err("Cannot open workshop database"))?;
    let args: Vec<_> = args.iter().map(String::as_str).collect();
    match args.as_slice() {
        ["permissions", "list"] => {
            let roster = permissions::roster(&pool)
                .await
                .map_err(|e| e.to_string())?;
            answer(&serde_json::to_string(&roster).map_err(|e| e.to_string())?)?;
        }
        ["permissions", "nominate", id] => {
            let id = uuid::Uuid::parse_str(id).map_err(|_invalid| "Expected a profile UUID")?;
            permissions::nominate(&pool, id)
                .await
                .map_err(|e| e.to_string())?;
            answer("Nomination saved. The selected profile must sign in again.")?;
        }
        ["permissions", "recover-admin"] => {
            let code = permissions::recovery_code(&pool)
                .await
                .map_err(|e| e.to_string())?;
            answer(&code.to_string())?;
        }
        _ => {
            return Err(
                "Usage: prism3d permissions list | nominate PROFILE_ID | recover-admin".into(),
            );
        }
    }
    Ok(())
}

async fn serve(listener: tokio::net::TcpListener, router: axum::Router) -> Result<(), String> {
    // Install the shutdown handler before announcing readiness. Docker sends SIGTERM.
    #[cfg(unix)]
    let mut terminate = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        .map_err(|error| format!("could not listen for SIGTERM: {error}"))?;
    let shutdown = async move {
        #[cfg(unix)]
        terminate.recv().await;
        #[cfg(not(unix))]
        let _ = tokio::signal::ctrl_c().await;
    };
    tracing::info!(address = ?listener.local_addr(), "prism3d listening");
    let draining = Arc::new(tokio::sync::Notify::new());
    let shutdown_started = draining.clone();
    let server = axum::serve(listener, router).with_graceful_shutdown(async move {
        shutdown.await;
        shutdown_started.notify_one();
    });
    tokio::select! {
        result = server.into_future() => result.map_err(|error| format!("server failed: {error}")),
        () = drain_deadline(&draining) => Ok(()),
    }
}

async fn drain_deadline(draining: &tokio::sync::Notify) {
    draining.notified().await;
    // Long-lived streams may never finish on their own. After this period the runtime drops them.
    tokio::time::sleep(SHUTDOWN_DRAIN).await;
}
