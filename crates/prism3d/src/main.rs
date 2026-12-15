use std::env;
use std::net::SocketAddr;
use std::process::ExitCode;
use std::sync::Arc;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use prism3d::AppState;
use prism3d::NewProvider;
use prism3d::bootstrap_provider;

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

/// Everything the service reads from its environment, checked before anything starts.
struct Config {
    database_url: String,
    session_key: Vec<u8>,
    public_url: String,
    bind: SocketAddr,
    bootstrap: Option<NewProvider>,
}

/// Where the image puts the filament catalog it builds; `PRISM3D_FILAMENTS` overrides it.
const DEFAULT_FILAMENTS: &str = "/usr/share/prism3d/filaments.json";

fn config() -> Result<Config, String> {
    let database_url = env::var("DATABASE_URL").map_err(|_| "DATABASE_URL is required")?;
    let session_key = env::var("PRISM3D_SESSION_KEY")
        .ok()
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
    let bootstrap = bootstrap_from_env()
        .map_err(|error| format!("identity provider configuration is invalid: {error}"))?;
    Ok(Config {
        database_url,
        session_key,
        public_url,
        bind,
        bootstrap,
    })
}

/// Migrates, seeds the first provider, resumes printer sessions, then serves.
async fn run() -> Result<(), String> {
    let config = config()?;
    let pool = sqlx::PgPool::connect(&config.database_url)
        .await
        .map_err(|error| format!("database connection failed: {error}"))?;
    prism3d::migrate(&pool)
        .await
        .map_err(|error| format!("database migration failed: {error}"))?;
    if let Some(provider) = &config.bootstrap {
        bootstrap_provider(&pool, provider)
            .await
            .map_err(|error| format!("identity provider bootstrap failed: {error}"))?;
    }
    // The first person to sign in enters this code to make the first profile (ADR 0004). It is
    // printed for whoever runs the deployment, and works only while no profile exists.
    if let Some(code) = prism3d::setup_code(&pool)
        .await
        .map_err(|error| format!("setup code failed: {error}"))?
    {
        tracing::warn!("No one has signed in yet. Setup code: {code}");
    }
    let web_root = prism3d::web_root();
    let cameras = prism3d::Cameras::new(std::time::Duration::from_secs(10));
    let sessions = prism3d::Sessions::default().seeing(cameras.clone());
    let filaments = Arc::new(prism3d::Catalog::load(std::path::Path::new(
        &env::var("PRISM3D_FILAMENTS").unwrap_or_else(|_| DEFAULT_FILAMENTS.to_string()),
    )));
    let changes = prism3d::Changes::start(pool.clone(), filaments.clone(), sessions.clone())
        .await
        .map_err(|error| format!("listening for printer changes failed: {error}"))?;
    let state = AppState {
        pool,
        session_key: Arc::new(config.session_key),
        public_url: config.public_url,
        http: reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(10))
            .build()
            .map_err(|error| format!("http client failed: {error}"))?,
        sessions,
        cameras,
        workshop_index: std::fs::read_to_string(web_root.join("index.html")).ok(),
        web_root,
        filaments,
        changes,
    };
    prism3d::resume(&state.pool, &state.http, &state.sessions)
        .await
        .map_err(|error| format!("printer sessions failed to resume: {error}"))?;
    let listener = tokio::net::TcpListener::bind(config.bind)
        .await
        .map_err(|error| format!("bind failed: {error}"))?;
    axum::serve(listener, prism3d::router(state))
        .await
        .map_err(|error| format!("server failed: {error}"))
}

fn decode_key(value: String) -> Option<Vec<u8>> {
    let key = STANDARD.decode(value.trim()).ok()?;
    if key.len() < 32 { None } else { Some(key) }
}

fn bootstrap_from_env() -> Result<Option<NewProvider>, &'static str> {
    let Ok(client_id) = env::var("PRISM3D_PROVIDER_CLIENT_ID") else {
        return Ok(None);
    };
    if client_id.trim().is_empty() {
        return Ok(None);
    }
    let provider = NewProvider {
        name: nonempty("PRISM3D_PROVIDER_NAME").unwrap_or_else(|| "Sign in".to_string()),
        protocol: nonempty("PRISM3D_PROVIDER_PROTOCOL").unwrap_or_else(|| "oidc".to_string()),
        issuer_url: nonempty("PRISM3D_PROVIDER_ISSUER"),
        authorize_url: nonempty("PRISM3D_PROVIDER_AUTHORIZE_URL"),
        token_url: nonempty("PRISM3D_PROVIDER_TOKEN_URL"),
        user_url: nonempty("PRISM3D_PROVIDER_USER_URL"),
        scope: nonempty("PRISM3D_PROVIDER_SCOPE"),
        response_mode: nonempty("PRISM3D_PROVIDER_RESPONSE_MODE")
            .unwrap_or_else(|| "query".to_string()),
        client_id,
        client_secret: env::var("PRISM3D_PROVIDER_CLIENT_SECRET").unwrap_or_default(),
        enabled: true,
    };
    provider.validate()?;
    Ok(Some(provider))
}

fn nonempty(name: &str) -> Option<String> {
    env::var(name).ok().filter(|value| !value.trim().is_empty())
}
