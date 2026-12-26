//! Home Assistant App only (ADR 0004). Human and machine requests enter on
//! different sockets. Neither listener mounts the local sign-in router.

use std::net::SocketAddr;
use std::sync::Arc;

use axum::extract::{ConnectInfo, Request, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{Html, IntoResponse, Redirect, Response};
use axum::routing::get;
use axum::{Extension, Json, Router};
use prism3d_host::{
    HostDatabaseConfig, HostPool, StartupError, checked_settings_key, help_documents,
    read_settings_key, supervisor_settings_routes,
};
use prism3d_identity::ingress::{Ingress, SUPERVISOR, VerifiedUser, prefix};
use tokio::net::TcpListener;
use tower_http::set_header::SetResponseHeaderLayer;

use crate::{
    AppState, Settings, Sources, StartError, access, api_clients, api_token, caller_address,
    public_api, spoolman, web,
};
use crate::{
    host_database::prepare_host,
    start_error::unread,
    startup::{prepare, sensor_ports},
};

#[derive(Clone)]
pub(super) struct Prefix(pub String);

/// Never merge these routers: the human listener trusts Supervisor, the
/// optional integration listener authenticates machines independently.
pub struct HomeAssistant {
    pub ingress: (TcpListener, Router),
    pub integrations: Option<(TcpListener, Router)>,
}

pub async fn run(
    settings: &Settings,
    lookup: impl Fn(&str) -> Option<String>,
    database: impl FnOnce() -> Result<HostDatabaseConfig, StartupError>,
) -> Result<(), StartError> {
    let verifier = Ingress::new(lookup("SUPERVISOR_TOKEN").unwrap_or_default())?;
    let app = start_with_database(settings, verifier, lookup, database).await?;
    let (listener, router) = app.ingress;
    let human = crate::serve(listener, router);
    if let Some((listener, router)) = app.integrations {
        tokio::try_join!(human, crate::serve(listener, router))?;
        Ok(())
    } else {
        human.await
    }
}

pub async fn start_home_assistant(
    settings: &Settings,
    verifier: Ingress,
    lookup: impl Fn(&str) -> Option<String>,
) -> Result<HomeAssistant, StartError> {
    start_with_database(settings, verifier, &lookup, || {
        HostDatabaseConfig::from_lookup(&lookup)
    })
    .await
}

async fn start_with_database(
    settings: &Settings,
    verifier: Ingress,
    lookup: impl Fn(&str) -> Option<String>,
    database: impl FnOnce() -> Result<HostDatabaseConfig, StartupError>,
) -> Result<HomeAssistant, StartError> {
    if settings.mode != crate::Mode::HomeAssistant {
        return Err("Supervisor ingress requires the Home Assistant App database".into());
    }
    let (key, replace) = read_settings_key(&lookup)?;
    let integrations = lookup("FILAMENT_INTEGRATION_BIND")
        .map(|address| address.parse::<SocketAddr>())
        .transpose()
        .map_err(|_not_an_address| "FILAMENT_INTEGRATION_BIND must be an ip:port address")?;
    let host = prepare_host(settings, &database()?).await?;
    let (listener, state) = prepare(settings).await?;
    let index = web::standalone_index(&settings.web_root).await?;
    let key = checked_settings_key(&host, key, replace)
        .await
        .map_err(unread("Cannot check the App settings key"))?;
    let (sources, sensors, bindings) = sensor_ports(&host, &state.pool);
    let shared = supervisor_settings_routes(
        host.clone(),
        verifier.clone(),
        key.map(Arc::new),
        Default::default(),
        sensors,
        bindings,
    )
    .await
    .map_err(unread("Cannot load Home Assistant App sensor source"))?;
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    let shared = shared.merge(prism3d_host::storage::ingress_routes(
        crate::standalone::storage(&host, settings, lookup).await?,
    ));
    let router = human(
        state.clone(),
        Human {
            verifier,
            host,
            index,
        },
        shared,
        sources.clone(),
        &settings.web_root,
    );
    tokio::spawn(crate::automatic::watch(state.pool.clone(), sources));
    let integrations = if let Some(address) = integrations {
        let private = TcpListener::bind(address)
            .await
            .map_err(|e| format!("integration bind failed: {e}"))?;
        Some((private, machines(state)))
    } else {
        None
    };
    Ok(HomeAssistant {
        ingress: (listener, router),
        integrations,
    })
}

#[derive(Clone)]
struct Human {
    verifier: Ingress,
    host: HostPool,
    index: Option<Arc<str>>,
}

fn human(
    state: AppState,
    human: Human,
    shared: Router,
    sources: Sources,
    root: &std::path::Path,
) -> Router {
    let clients = api_clients::routes().route_layer(middleware::from_fn(access::administration));
    let entry = get({
        let index = human.index.clone();
        move |Extension(base): Extension<Prefix>| async move {
            index
                .map(|html| document(&html, &base.0))
                .ok_or(StatusCode::NOT_FOUND)
        }
    });
    // Reject invalid Help IDs before authentication can return a denial document.
    let verified = middleware::from_fn_with_state(human, authenticate);
    let help = help_documents(entry.clone().route_layer(verified.clone()));
    let pages = web::pages(entry.clone(), state.clone())
        .route("/settings", entry)
        .route(
            "/",
            get(|Extension(base): Extension<Prefix>| async move {
                Redirect::to(&format!("{}/filament", base.0))
            }),
        );
    crate::private_routes(&state, sources)
        .merge(clients)
        .merge(shared.with_state(()))
        .route("/api/session/permissions", get(permissions))
        .merge(pages)
        .route_layer(verified)
        .merge(help)
        .nest_service(
            "/filament/assets",
            tower_http::services::ServeDir::new(root.join("assets")),
        )
        .layer(middleware::from_fn(supervisor_only))
        .route("/api/filament/health", get(health))
        .layer(SetResponseHeaderLayer::if_not_present(
            header::CACHE_CONTROL,
            HeaderValue::from_static("private, no-store"),
        ))
        .layer(SetResponseHeaderLayer::overriding(
            header::REFERRER_POLICY,
            HeaderValue::from_static("no-referrer"),
        ))
        .with_state(state)
}

fn document(index: &str, base: &str) -> Html<String> {
    // The prefix is validated before it is put into HTML. Assets are local
    // to this request, not relative to the current (possibly deep) bookmark.
    Html(
        index
            .replacen(
                r#"data-filament-host="standalone""#,
                &format!(r#"data-filament-host="home-assistant" data-ingress-path="{base}""#),
                1,
            )
            .replace("/filament/assets/", &format!("{base}/filament/assets/")),
    )
}

async fn health(ConnectInfo(peer): ConnectInfo<SocketAddr>) -> StatusCode {
    if peer.ip().is_loopback() {
        StatusCode::OK
    } else {
        StatusCode::FORBIDDEN
    }
}

async fn permissions(Extension(user): Extension<VerifiedUser>) -> Response {
    Json(user.access()).into_response()
}

async fn supervisor_only(
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    mut request: Request,
    next: Next,
) -> Result<Response, StatusCode> {
    let base = prefix(peer.ip(), request.headers())?.to_owned();
    request.extensions_mut().insert(Prefix(base));
    Ok(next.run(request).await)
}

async fn authenticate(
    State(Human {
        verifier,
        host,
        index,
    }): State<Human>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    Extension(base): Extension<Prefix>,
    mut request: Request,
    next: Next,
) -> Response {
    let user = match verifier.verify(peer.ip(), request.headers()).await {
        Ok(user) => user,
        Err(status) => {
            // Only the empty shell can render the access-denied page. Keep
            // the refusal status; never run a protected handler or redirect.
            if let Some(index) = index
                && matches!(
                    request.uri().path().split('/').nth(1),
                    Some("" | "filament" | "settings" | "help")
                )
            {
                return (status, document(&index, &base.0)).into_response();
            }
            return denied(status);
        }
    };
    if !prism3d_identity::matches_profile(request.headers(), user.profile()) {
        return denied(StatusCode::UNAUTHORIZED);
    }
    // Only the stable ID is persisted for foreign keys. Never save a grant,
    // a display name, an ingress session or a Supervisor token.
    if prism3d_host::record_supervisor_profile(&host, &user)
        .await
        .is_err()
    {
        return denied(StatusCode::SERVICE_UNAVAILABLE);
    }
    strip_identity(request.headers_mut());
    request.headers_mut().remove(header::AUTHORIZATION);
    request.headers_mut().extend(user.identity().headers());
    request.extensions_mut().insert(user);
    next.run(request).await
}

pub(super) fn denied(status: StatusCode) -> Response {
    prism3d_identity::error::ApiError::Ingress(status).into_response()
}

fn strip_identity(headers: &mut axum::http::HeaderMap) {
    headers.remove(header::COOKIE);
    let names: Vec<_> = headers
        .keys()
        .filter(|name| {
            let name = name.as_str();
            name.starts_with("x-prism3d-")
                || name.starts_with("x-remote-user-")
                || name.starts_with("x-forwarded-")
                || name.starts_with("x-ingress-")
        })
        .cloned()
        .collect();
    for name in names {
        headers.remove(name);
    }
}

/// The optional, private integration socket exposes no human routes. An
/// ingress hop is not evidence of an allowlisted machine's source address.
fn machines(state: AppState) -> Router {
    api_token::routes()
        .merge(public_api::routes())
        .merge(spoolman::routes(state.clone()))
        .route_layer(middleware::from_fn(integration))
        .with_state(state)
}

async fn integration(
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    mut request: Request,
    next: Next,
) -> Result<Response, StatusCode> {
    let ip = peer.ip().to_canonical();
    if ip == SUPERVISOR {
        return Err(StatusCode::FORBIDDEN);
    }
    strip_identity(request.headers_mut());
    request.headers_mut().insert(
        caller_address::CLIENT_ADDRESS,
        HeaderValue::from_str(&ip.to_string()).or(Err(StatusCode::FORBIDDEN))?,
    );
    Ok(next.run(request).await)
}
