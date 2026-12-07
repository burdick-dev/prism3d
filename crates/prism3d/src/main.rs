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
    let database_url = match env::var("DATABASE_URL") {
        Ok(url) => url,
        Err(_) => {
            tracing::error!("DATABASE_URL is required");
            return ExitCode::from(1);
        }
    };
    let session_key = match env::var("PRISM3D_SESSION_KEY").ok().and_then(decode_key) {
        Some(key) => key,
        None => {
            tracing::error!("PRISM3D_SESSION_KEY must be base64 for at least 32 bytes");
            return ExitCode::from(1);
        }
    };
    let public_url = match env::var("PRISM3D_PUBLIC_URL")
        .ok()
        .and_then(|url| prism3d::public_origin(&url))
    {
        Some(url) => url,
        None => {
            tracing::error!("PRISM3D_PUBLIC_URL must be an https origin, or http on localhost");
            return ExitCode::from(1);
        }
    };
    let bind = match env::var("PRISM3D_BIND") {
        Ok(value) => match value.parse::<SocketAddr>() {
            Ok(address) => address,
            Err(_) => {
                tracing::error!("PRISM3D_BIND must be an ip:port address");
                return ExitCode::from(1);
            }
        },
        Err(_) => SocketAddr::from(([0, 0, 0, 0], 8080)),
    };
    let bootstrap = match bootstrap_from_env() {
        Ok(provider) => provider,
        Err(error) => {
            tracing::error!("identity provider configuration is invalid: {error}");
            return ExitCode::from(1);
        }
    };

    let pool = match sqlx::PgPool::connect(&database_url).await {
        Ok(pool) => pool,
        Err(error) => {
            tracing::error!("database connection failed: {error}");
            return ExitCode::from(1);
        }
    };
    if let Err(error) = prism3d::migrate(&pool).await {
        tracing::error!("database migration failed: {error}");
        return ExitCode::from(1);
    }
    if let Some(provider) = &bootstrap
        && let Err(error) = bootstrap_provider(&pool, provider).await
    {
        tracing::error!("identity provider bootstrap failed: {error}");
        return ExitCode::from(1);
    }

    let web_root = prism3d::web_root();
    let state = AppState {
        pool,
        session_key: Arc::new(session_key),
        public_url,
        http: reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(10))
            .build()
            .expect("http client"),
        sessions: prism3d::Sessions::default(),
        workshop_index: std::fs::read_to_string(web_root.join("index.html")).ok(),
        web_root,
    };
    if let Err(error) = prism3d::resume(&state.pool, &state.http, &state.sessions).await {
        tracing::error!("printer sessions failed to resume: {error}");
        return ExitCode::from(1);
    }
    let listener = match tokio::net::TcpListener::bind(bind).await {
        Ok(listener) => listener,
        Err(error) => {
            tracing::error!("bind failed: {error}");
            return ExitCode::from(1);
        }
    };
    if let Err(error) = axum::serve(listener, prism3d::router(state)).await {
        tracing::error!("server failed: {error}");
        return ExitCode::from(1);
    }
    ExitCode::SUCCESS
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
