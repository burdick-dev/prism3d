use std::env;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use printer_service::{Equipment, Runtime, database::Pool};
use prism3d::AppState;
use prism3d_host::{
    BundleConfig, HostDatabaseConfig, LocalIdentity, StartupError, WorkshopProfile,
};
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

mod clip_storage;
mod filament_mount;
mod machines_database;
mod owner_databases;
mod production_mount;
mod server;

#[derive(Debug, thiserror::Error)]
enum RunError {
    #[error(transparent)]
    Clips(#[from] clip_storage::Error),
    #[error("Home Assistant settings could not be loaded")]
    HomeAssistantSettings,
    #[error(transparent)]
    Production(#[from] production_mount::StartError),
    #[error(transparent)]
    Machines(#[from] machines_database::Error),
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
        [command] if command == "migrate" => owner_databases::migrate().await,
        [command] if command == "migrate-clips" => clip_storage::migrate().await,
        [command, path] if command == "check-filament-catalog" => {
            let result = filament_service::check_catalog(std::path::Path::new(path));
            result
                .map(|summary| tracing::info!("{summary}"))
                .map_err(|error| RunError::Other(error.to_string()))
        }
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
/// Migrates, resumes printer sessions, then serves.
async fn run() -> Result<(), RunError> {
    let config = BundleConfig::from_env().map_err(host_diagnostic)?;
    let owner_databases::Installed {
        host: host_pool,
        machines,
        filament,
        production,
    } = owner_databases::prepare(&config.database).await?;
    let proxy_socket = filament_mount::proxy_socket(filament.is_some())?;
    let workshop = WorkshopProfile::configured(production.is_some());
    let clips = clip_storage::open(workshop).await?;
    let proxy = server::Proxy::bind(proxy_socket).await?;
    // Set only after the old settings key is lost for good: keys it sealed are then forgotten.
    let replace = env::var("PRISM3D_SETTINGS_KEY_REPLACE").is_ok_and(|value| value == "true");
    let host_key =
        prism3d_host::checked_settings_key(&host_pool, config.settings_key.clone(), replace)
            .await
            .map_err(|error| format!("checking the Host settings key failed: {error}"))?;
    let machines_key = prism3d::checked_settings_key(&machines, config.settings_key, replace)
        .await
        .map_err(|error| format!("checking the Machines settings key failed: {error}"))?;
    // The first person to sign in enters this code to make the first profile (ADR 0004). It is
    // printed for whoever runs the deployment, and works only while no profile exists.
    if let Some(code) = config
        .identity
        .prepare(&host_pool)
        .await
        .map_err(host_diagnostic)?
    {
        tracing::warn!("No one has signed in yet. Setup code: {code}");
    }
    let web_root = prism3d::web_root();
    let host = config
        .identity
        .into_host(host_pool, &web_root, workshop.document())
        .map_err(host_diagnostic)?;
    let identity = Arc::new(LocalIdentity::new(host.clone()));
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    let storage = clip_storage::settings(
        workshop,
        clips.as_ref(),
        identity.clone(),
        host.pool.sqlite().or_else(|| machines.sqlite()),
    )
    .await?;
    let printer = initialize_printers(&machines, &host, &identity, clips.as_ref()).await?;
    let (filament_routes, home_assistant) =
        filament_mount::configure(filament, &host, &machines, &identity, &printer, workshop)
            .await?;
    let settings = prism3d_host::settings_routes(
        &host,
        host_key.map(Arc::new),
        prism3d::AiReach::default(),
        home_assistant,
    );
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    let settings = settings.merge(storage);
    let state = AppState {
        pool: machines,
        printer,
        identity,
        public_url: host.public_url.clone(),
        settings_key: machines_key.map(Arc::new),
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
    let tier_pool = state.pool.clone();
    let production = production.map_or_else(axum::Router::new, |app| app.routes(host.clone()));
    let router = prism3d::router(host, &web_root, settings, state, workshop, production)
        .merge(filament_routes);
    clip_storage::supervise(clips, tier_pool, server::serve(listener, proxy, router))
        .await
        .map_err(RunError::Other)
}

async fn initialize_printers(
    pool: &Pool,
    host: &prism3d_host::Host,
    identity: &Arc<LocalIdentity>,
    clips: Option<&clip_storage::Mount>,
) -> Result<Runtime, String> {
    let catalog = env::var("PRISM3D_FILAMENTS").unwrap_or_else(|_| DEFAULT_FILAMENTS.to_string());
    let usb = env::var("PRISM3D_USB_CAMERAS").unwrap_or_default();
    let equipment = Equipment::configured(std::path::Path::new(&catalog), &usb)?;
    // Same timeout as before, without borrowing the Host client's state.
    let http = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .build()
        .map_err(|error| format!("http client failed: {error}"))?;
    let ports = prism3d::printer_ports(pool.clone(), host.pool.clone(), http, identity.clone());
    Runtime::initialize_with_storage(ports, equipment, clips.map(|mount| mount.storage.clone()))
        .await
        .map_err(|error| format!("initializing Machines failed: {error}"))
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

/// Deployment-only operations use the migrated Host database, not the
/// web listener. Never resume printers or emit a recovery code in server logs.
async fn permissions_command(args: &[String]) -> Result<(), String> {
    use prism3d::permissions;
    let database = HostDatabaseConfig::from_env().map_err(host_diagnostic)?;
    let pool = database
        .connect_existing()
        .await
        .or(Err("Cannot open Host database"))?;
    if !prism3d_host::validate_local_database(&pool)
        .await
        .or(Err("Cannot verify Host database"))?
    {
        let setting = if database.postgres_url().is_some() {
            "DATABASE_URL"
        } else {
            "PRISM3D_HOST_SQLITE_PATH"
        };
        return Err(format!(
            "{setting} must select the initialized local Host database"
        ));
    }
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
