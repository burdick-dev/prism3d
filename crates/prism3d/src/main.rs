use std::env;
use std::future::IntoFuture;
use std::net::SocketAddr;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use prism3d::{AppState, HomeAssistantMonitor, Provider};
use prism3d_identity::cookie::{SessionKey, decode_key};
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

#[tokio::main]
async fn main() -> ExitCode {
    tracing_subscriber::registry()
        // Tungstenite logs frame payloads, close reasons and raw handshake
        // headers (including Moonraker keys). Keep them out of trace logs.
        // WebRTC protocol traces can contain SDP, ICE credentials and media.
        // This filter applies even when RUST_LOG requests protocol tracing.
        .with(tracing_subscriber::filter::filter_fn(|metadata| {
            !metadata.target().starts_with("tungstenite::protocol")
                && !metadata.target().starts_with("tungstenite::handshake")
                && !metadata.target().starts_with("rtc::")
                && !metadata.target().starts_with("rtc_")
        }))
        .with(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .with(tracing_subscriber::fmt::layer())
        .init();
    let args: Vec<_> = env::args().skip(1).collect();
    let result = if args.is_empty() {
        run().await
    } else {
        permissions_command(&args).await
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            tracing::error!("{message}");
            ExitCode::from(1)
        }
    }
}

/// Everything the service reads from its environment, checked before anything starts.
struct Config {
    database_url: String,
    session_key: SessionKey,
    public_url: String,
    bind: SocketAddr,
    providers: Vec<Provider>,
    settings_key: Option<prism3d::SettingsKey>,
}

/// Where the image puts the filament catalog it builds; `PRISM3D_FILAMENTS` overrides it.
const DEFAULT_FILAMENTS: &str = "/usr/share/prism3d/filaments.json";
const SHUTDOWN_DRAIN: Duration = Duration::from_secs(1);

fn config() -> Result<Config, String> {
    let database_url = env::var("DATABASE_URL").map_err(|_| "DATABASE_URL is required")?;
    let session_key = env::var("PRISM3D_SESSION_KEY")
        .ok()
        .as_deref()
        .and_then(decode_key)
        .ok_or("PRISM3D_SESSION_KEY must be base64 for at least 32 bytes")?;
    let public_url = env::var("PRISM3D_PUBLIC_URL")
        .ok()
        .and_then(|url| prism3d::public_origin(&url))
        .ok_or("PRISM3D_PUBLIC_URL must be an https origin, or http on localhost")?;
    let bind = match env::var("PRISM3D_BIND") {
        Ok(value) => value
            .parse::<SocketAddr>()
            .map_err(|_| "PRISM3D_BIND must be an ip:port address")?,
        Err(_) => SocketAddr::from(([0, 0, 0, 0], 8080)),
    };
    // The identity providers the deployment lists, or none without a file (ADR 0004).
    let providers = prism3d::read_providers_file(
        env::var("PRISM3D_PROVIDERS_FILE").ok().as_deref(),
        &prism3d::Secrets::deployment(),
    )?;
    let settings_key = prism3d::SettingsKey::configured(env::var("PRISM3D_SETTINGS_KEY_FILE"))?;
    Ok(Config {
        database_url,
        session_key,
        public_url,
        bind,
        providers,
        settings_key,
    })
}

/// Migrates, resumes printer sessions, then serves.
async fn run() -> Result<(), String> {
    let config = config()?;
    let pool = sqlx::PgPool::connect(&config.database_url)
        .await
        .map_err(|error| format!("database connection failed: {error}"))?;
    prism3d::migrate(&pool)
        .await
        .map_err(|error| format!("database migration failed: {error}"))?;
    // Set only after the old settings key is lost for good: keys it sealed are then forgotten.
    let replace = env::var("PRISM3D_SETTINGS_KEY_REPLACE").is_ok_and(|value| value == "true");
    let settings_key = prism3d::checked_settings_key(&pool, config.settings_key, replace)
        .await
        .map_err(|error| format!("checking the settings key failed: {error}"))?;
    // The first person to sign in enters this code to make the first profile (ADR 0004). It is
    // printed for whoever runs the deployment, and works only while no profile exists.
    if let Some(code) = prism3d_identity::sign_in::prepare(&pool, &config.providers)
        .await
        .map_err(|error| format!("sign-in startup failed: {error}"))?
    {
        tracing::warn!("No one has signed in yet. Setup code: {code}");
    }
    let web_root = prism3d::web_root();
    let bambu = prism3d::BambuTrust::default();
    let cameras = prism3d::Cameras::new(std::time::Duration::from_secs(10))
        .trusting_bambu(bambu.clone())
        .with_usb_mode(&env::var("PRISM3D_USB_CAMERAS").unwrap_or_default())?;
    let sessions = prism3d::Sessions::default()
        .trusting_bambu(bambu)
        .seeing(cameras.clone());
    let filaments = Arc::new(prism3d::Catalog::load(std::path::Path::new(
        &env::var("PRISM3D_FILAMENTS").unwrap_or_else(|_| DEFAULT_FILAMENTS.to_string()),
    )));
    let changes = prism3d::Changes::start(pool.clone(), filaments.clone(), sessions.clone())
        .await
        .map_err(|error| format!("listening for printer changes failed: {error}"))?;
    let home_assistant = HomeAssistantMonitor::start(&pool)
        .await
        .map_err(|_| "Home Assistant settings could not be loaded")?;
    let state = AppState {
        host: prism3d_identity::Host {
            product: prism3d_identity::Product::Prism3D,
            pool,
            session_key: Arc::new(config.session_key),
            public_url: config.public_url,
            providers: Arc::new(config.providers),
            http: reqwest::Client::builder()
                .timeout(std::time::Duration::from_secs(10))
                .build()
                .map_err(|error| format!("http client failed: {error}"))?,
            web_index: std::fs::read_to_string(web_root.join("index.html"))
                .ok()
                .map(Into::into),
        },
        sessions,
        cameras,
        web_root,
        filaments,
        changes,
        home_assistant,
        settings_key: settings_key.map(Arc::new),
        prusa: prism3d::prusa::Connector::default(),
        ai_reach: prism3d::AiReach::default(),
    };
    prism3d::resume(&state.pool, &state.http, &state.sessions)
        .await
        .map_err(|error| format!("printer sessions failed to resume: {error}"))?;
    let listener = tokio::net::TcpListener::bind(config.bind)
        .await
        .map_err(|error| format!("bind failed: {error}"))?;
    serve(listener, prism3d::router(state)).await
}

/// Deployment-only operations use the migrated workshop database, not the
/// web listener. Never resume printers or emit a recovery code in server logs.
async fn permissions_command(args: &[String]) -> Result<(), String> {
    use prism3d::permissions;
    let url = env::var("DATABASE_URL").map_err(|_| "DATABASE_URL is required")?;
    let pool = sqlx::PgPool::connect(&url)
        .await
        .map_err(|_| "Cannot open workshop database")?;
    let args: Vec<_> = args.iter().map(String::as_str).collect();
    match args.as_slice() {
        ["permissions", "list"] => {
            let roster = permissions::roster(&pool)
                .await
                .map_err(|e| e.to_string())?;
            println!(
                "{}",
                serde_json::to_string(&roster).map_err(|e| e.to_string())?
            );
        }
        ["permissions", "nominate", id] => {
            let id = uuid::Uuid::parse_str(id).map_err(|_| "Expected a profile UUID")?;
            permissions::nominate(&pool, id)
                .await
                .map_err(|e| e.to_string())?;
            println!("Nomination saved. The selected profile must sign in again.");
        }
        ["permissions", "recover-admin"] => {
            let code = permissions::recovery_code(&pool)
                .await
                .map_err(|e| e.to_string())?;
            println!("{code}");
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
