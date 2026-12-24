//! The bundle's HTTP admission runs locally under the same Host as Machines.
//! Caddy is only an ingress and source-address hop, not an identity issuer.

use std::sync::Arc;

use axum::extract::{Request, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::{Extension, Router};
use prism3d_host::{Host, LocalIdentity, admission};
use prism3d_identity::{
    ForwardedIdentity, matches_profile,
    sign_in::{self, Target},
};

use crate::{AppState, caller_address};

/// Set only by the trusted local proxy listener, never constructed from headers.
#[derive(Clone)]
pub struct ProxyIngress;

pub(super) fn routes(
    host: Host,
    identity: Arc<LocalIdentity>,
    private: Router<AppState>,
    clients: Router<AppState>,
    public: Router<AppState>,
    documents: Router<AppState>,
) -> Router<AppState> {
    private
        .route_layer(middleware::from_fn_with_state(
            (host.clone(), identity.clone(), Target::Inventory),
            authenticate,
        ))
        .merge(clients.route_layer(middleware::from_fn_with_state(
            (host.clone(), identity, Target::Clients),
            authenticate,
        )))
        .merge(admission::public_api_routes(host.clone(), public))
        .merge(documents.route_layer(middleware::from_fn_with_state(host.clone(), document)))
        .route(
            "/api/filament/health",
            axum::routing::get(health).with_state(host),
        )
}

async fn health(
    State(host): State<Host>,
    proxy: Option<Extension<ProxyIngress>>,
    headers: HeaderMap,
) -> Result<&'static str, StatusCode> {
    // Direct local readiness probes have no cookie. The public path keeps the
    // same admission as other private Filament routes.
    if proxy.is_some() {
        sign_in::authorize(&host, &headers, Target::Inventory).await?;
    }
    Ok("ok")
}

async fn document(State(host): State<Host>, request: Request, next: Next) -> Response {
    match sign_in::authorize(&host, request.headers(), Target::Inventory).await {
        Ok(_) => next.run(request).await,
        Err(StatusCode::UNAUTHORIZED) => (
            StatusCode::FOUND,
            [(header::LOCATION, format!("/login/return{}", request.uri()))],
        )
            .into_response(),
        Err(status) => status.into_response(),
    }
}

async fn authenticate(
    State((host, identity, target)): State<(Host, Arc<LocalIdentity>, Target)>,
    mut request: Request,
    next: Next,
) -> Result<Response, StatusCode> {
    let admitted = sign_in::authorize(&host, request.headers(), target).await?;
    let caller = match admitted {
        ForwardedIdentity::Guest => identity.verified_guest().await,
        ForwardedIdentity::Member(profile) | ForwardedIdentity::Admin(profile) => {
            if !matches_profile(request.headers(), profile) {
                return Err(StatusCode::FORBIDDEN);
            }
            identity
                .verified_session(request.headers())
                .await
                .map(|session| {
                    session
                        .filter(|(_, id)| uuid::Uuid::from(*id) == profile)
                        .map(|(caller, _)| caller)
                })
        }
    }
    .map_err(|error| {
        tracing::error!(%error, "Filament caller could not be verified");
        StatusCode::SERVICE_UNAVAILABLE
    })?
    .ok_or(StatusCode::UNAUTHORIZED)?;
    request.extensions_mut().insert(Arc::new(caller));
    let headers = request.headers_mut();
    headers.remove(header::COOKIE);
    headers.extend(admitted.headers());
    Ok(next.run(request).await)
}

/// Do not let a direct connection impersonate either an authenticated profile
/// or Caddy's view of a client's address.
pub(super) async fn sanitize(mut request: Request, next: Next) -> Response {
    let proxied = request.extensions().get::<ProxyIngress>().is_some();
    let path = request.uri().path();
    let request_is_integration =
        path.starts_with("/spoolman/") || path.starts_with("/api/filament/v1/");
    let headers = request.headers_mut();
    headers.remove("x-prism3d-role");
    headers.remove("x-prism3d-profile");
    if request_is_integration {
        headers.remove(header::COOKIE);
    }
    if !proxied {
        headers.remove(caller_address::CLIENT_ADDRESS);
        headers.remove(caller_address::FORWARDED_FOR);
    }
    next.run(request).await
}
