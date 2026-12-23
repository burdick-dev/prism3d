//! In the bundle Caddy asks Prism3D for an admission decision. Here the same
//! sign-in host runs inside Filament. Select the gate when mounting each route
//! group, never from a client-supplied URL prefix or a query parameter.

use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::extract::{MatchedPath, Request, State};
use axum::http::{StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;
use prism3d_ai::SettingsKey;
use prism3d_identity::ForwardedIdentity;
use prism3d_identity::cookie::{SessionKey, decode_key, open_session};
use prism3d_identity::cookie_headers::{SESSION_COOKIE, named_cookie};
use prism3d_identity::sign_in::{self, Target};
use prism3d_identity::{Host, Provider, Secrets, bootstrap, read_providers_file};
use sqlx::PgPool;

use crate::start_error::unread;
use crate::{AppState, Mode, Settings, StartError};

/// Local credentials never enter the bundled service or its inventory state.
pub struct LocalConfig {
    pub session_key: SessionKey,
    pub providers: Vec<Provider>,
    pub settings_key: Option<SettingsKey>,
    pub replace_settings_key: bool,
}

pub fn configuration(lookup: impl Fn(&str) -> Option<String>) -> Result<LocalConfig, StartError> {
    let key = lookup("PRISM3D_SESSION_KEY")
        .as_deref()
        .and_then(decode_key)
        .ok_or(StartError::SessionKey)?;
    let providers = read_providers_file(
        lookup("PRISM3D_PROVIDERS_FILE").as_deref(),
        &Secrets {
            env: &lookup,
            ..Secrets::deployment()
        },
    )
    .map_err(StartError::Providers)?;
    let (settings_key, replace_settings_key) =
        settings_key(lookup).map_err(StartError::SettingsKey)?;
    Ok(LocalConfig {
        session_key: key,
        providers,
        settings_key,
        replace_settings_key,
    })
}

pub fn settings_key(
    lookup: impl Fn(&str) -> Option<String>,
) -> Result<(Option<SettingsKey>, bool), String> {
    let settings_key = SettingsKey::configured(
        lookup("PRISM3D_SETTINGS_KEY_FILE").ok_or(std::env::VarError::NotPresent),
    )?;
    let replace_settings_key = lookup("PRISM3D_SETTINGS_KEY_REPLACE").as_deref() == Some("true");
    if replace_settings_key && settings_key.is_none() {
        return Err("PRISM3D_SETTINGS_KEY_REPLACE requires PRISM3D_SETTINGS_KEY_FILE".into());
    }
    Ok((settings_key, replace_settings_key))
}

pub struct LocalHost {
    identity: Host,
    settings_key: Option<Arc<SettingsKey>>,
    home_assistant: prism3d_home_assistant::HomeAssistantMonitor,
}

pub async fn host(
    settings: &Settings,
    pool: PgPool,
    config: LocalConfig,
) -> Result<LocalHost, StartError> {
    let web_index = crate::web::standalone_index(&settings.web_root).await?;
    let settings_key =
        prism3d_ai::key_check::checked(&pool, config.settings_key, config.replace_settings_key)
            .await
            .map_err(|error| format!("settings key check failed: {error}"))?;
    let http = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .build()
        .map_err(|error| format!("http client failed: {error}"))?;
    if let Some(code) = sign_in::prepare(&pool, &config.providers)
        .await
        .map_err(|error| format!("sign-in startup failed: {error}"))?
    {
        tracing::warn!("No one has signed in yet. Setup code: {code}");
    }
    let home_assistant = prism3d_home_assistant::HomeAssistantMonitor::start(&pool)
        .await
        .map_err(unread("Cannot load Home Assistant settings"))?;
    let identity = Host {
        product: prism3d_identity::Product::Filament,
        pool,
        session_key: Arc::new(config.session_key),
        public_url: settings.public_url.clone(),
        providers: Arc::new(config.providers),
        http,
        web_index,
    };
    Ok(LocalHost {
        identity,
        settings_key: settings_key.map(Arc::new),
        home_assistant,
    })
}

pub fn routes(
    local: LocalHost,
    private: Router<AppState>,
    clients: Router<AppState>,
    public: Router<AppState>,
    state: AppState,
) -> Router<AppState> {
    let host = local.identity;
    let sensors = prism3d_home_assistant::manual_routes(host.clone(), local.home_assistant);
    // AI authenticates a profile itself, even in open mode. Mount outside the
    // inventory gate, which removes cookies and may admit a read-only Guest.
    let ai = prism3d_ai::routes(
        host.clone(),
        local.settings_key,
        prism3d_ai::Reach::default(),
    );
    let pages = crate::web::standalone(&host, state);
    let gate = |target| middleware::from_fn_with_state((host.clone(), target), authenticate);
    private
        .route_layer(gate(Target::Inventory))
        .merge(clients.route_layer(gate(Target::Clients)))
        .merge(public.route_layer(middleware::from_fn_with_state(host.clone(), public_api)))
        .merge(pages.route_layer(middleware::from_fn_with_state(host.clone(), page)))
        .route("/", get(|| async { Redirect::to("/filament") }))
        .merge(ai.with_state(()))
        .merge(sensors.with_state(()))
        .merge(sign_in::routes(host).with_state(()))
}

async fn authenticate(
    State((host, target)): State<(Host, Target)>,
    mut request: Request,
    next: Next,
) -> Result<Response, StatusCode> {
    let identity = sign_in::authorize(&host, request.headers(), target).await?;
    if let ForwardedIdentity::Admin(profile) = identity {
        // authorize already checked the provider, credential and grant. Keep only
        // that signed session for the write, never the cookie or the host key.
        let session = named_cookie(request.headers(), SESSION_COOKIE)
            .and_then(|value| open_session(&host.session_key, &value))
            .filter(|session| session.profile_id == profile)
            .ok_or(StatusCode::FORBIDDEN)?;
        request.extensions_mut().insert(session);
    }
    let headers = request.headers_mut();
    headers.remove(header::COOKIE);
    // A Guest has no profile header, so replacing only the returned keys is unsafe.
    headers.remove("x-prism3d-profile");
    headers.remove("x-prism3d-role");
    headers.extend(identity.headers());
    Ok(next.run(request).await)
}

async fn page(
    State(host): State<Host>,
    route: MatchedPath,
    request: Request,
    next: Next,
) -> Response {
    let target = match route.as_str() {
        "/settings" => Target::Profile,
        _ => Target::Inventory,
    };
    match sign_in::authorize(&host, request.headers(), target).await {
        Ok(_) => next.run(request).await,
        Err(StatusCode::UNAUTHORIZED) => {
            let path = request
                .uri()
                .path_and_query()
                .map_or("/filament", |p| p.as_str());
            sign_in::see_other(&format!("/login?next={}", urlencoding::encode(path)), None)
        }
        Err(status) => status.into_response(),
    }
}

async fn public_api(
    State(host): State<Host>,
    request: Request,
    next: Next,
) -> Result<Response, Response> {
    sign_in::allow_public_api(&host).await?;
    Ok(next.run(request).await)
}

/// Deployment shell only. Check the existing standalone history before
/// accessing profiles; never migrate or rotate a setup code from this command.
pub async fn permissions_command(
    args: &[String],
    lookup: impl Fn(&str) -> Option<String>,
) -> Result<String, String> {
    let args: Vec<_> = args.iter().map(String::as_str).collect();
    if !matches!(args.as_slice(), ["permissions", "list" | "recover-admin"]) {
        return Err("Usage: filament-service permissions list | recover-admin".into());
    }
    if Mode::parse(lookup("FILAMENT_MODE").as_deref())? != Mode::Standalone {
        return Err("bundled Filament uses Prism3D sign-in".into());
    }
    let pool = PgPool::connect(&lookup("DATABASE_URL").ok_or("DATABASE_URL is required")?)
        .await
        .map_err(unread("Cannot open Filament database"))?;
    let local: bool = sqlx::query_scalar(
        "select count(*)=2 from _filament_migrations where version in (0,33) and success",
    )
    .fetch_one(&pool)
    .await
    .map_err(unread("Cannot verify standalone migrations"))?;
    if !local {
        return Err("Start standalone Filament on its own database first".into());
    }
    if args[1] == "list" {
        let roster = bootstrap::roster(&pool).await.map_err(|e| e.to_string())?;
        serde_json::to_string(&roster).map_err(|e| e.to_string())
    } else {
        bootstrap::recovery_code(&pool)
            .await
            .map_err(|e| e.to_string())
    }
}
