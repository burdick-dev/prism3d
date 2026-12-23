//! In the bundle Caddy asks Prism3D for an admission decision. The standalone
//! release mounts the common Host locally. Select the gate with each route
//! group, never from a client-supplied URL prefix or a query parameter.

use axum::Router;
use axum::extract::{MatchedPath, Request, State};
use axum::http::{StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;
use prism3d_host::{
    HomeAssistantMonitor, LocalConfig, prepare_local, settings_routes, sign_in_routes,
};
use prism3d_identity::ForwardedIdentity;
use prism3d_identity::cookie::open_session;
use prism3d_identity::cookie_headers::{SESSION_COOKIE, named_cookie};
use prism3d_identity::sign_in::{self, Target};
use prism3d_identity::{Host, Product, bootstrap};
use sqlx::PgPool;

use crate::start_error::unread;
use crate::{AppState, Mode, Settings, StartError};

pub struct LocalHost {
    identity: Host,
    settings: Router,
}

pub async fn host(
    settings: &Settings,
    pool: PgPool,
    config: LocalConfig,
) -> Result<LocalHost, StartError> {
    let web_index = crate::web::standalone_index(&settings.web_root).await?;
    let host = prepare_local(
        config,
        pool.clone(),
        Product::Filament,
        settings.public_url.clone(),
        web_index,
    )
    .await?;
    if let Some(code) = host.setup_code {
        tracing::warn!("No one has signed in yet. Setup code: {code}");
    }
    let home_assistant = HomeAssistantMonitor::start(&pool)
        .await
        .map_err(unread("Cannot load Home Assistant settings"))?;
    let settings = settings_routes(
        &host.identity,
        host.settings_key,
        Default::default(),
        home_assistant,
    );
    Ok(LocalHost {
        identity: host.identity,
        settings,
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
    let pages = crate::web::standalone(host.web_index.clone(), state);
    let gate = |target| middleware::from_fn_with_state((host.clone(), target), authenticate);
    private
        .route_layer(gate(Target::Inventory))
        .merge(clients.route_layer(gate(Target::Clients)))
        .merge(public.route_layer(middleware::from_fn_with_state(host.clone(), public_api)))
        .merge(pages.route_layer(middleware::from_fn_with_state(host.clone(), page)))
        .route("/", get(|| async { Redirect::to("/filament") }))
        // Host settings authenticate even in open mode. The inventory gate
        // would strip the cookie or admit a read-only Guest.
        .merge(local.settings.with_state(()))
        .merge(sign_in_routes(host).with_state(()))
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
