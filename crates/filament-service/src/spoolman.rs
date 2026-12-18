//! The Spoolman-compatible API at `/spoolman` (ADR 0014), and who may reach it. It uses no sign-in:
//! every request and websocket is checked against the allowlist settings keeps, using the caller's
//! address as the proxy reports it in one header, and nothing else. A request with an `Origin`
//! header, which only browsers send, is refused whatever its address. Its routes follow the
//! contract in `api/spoolman/`; one not served yet answers 404 in Spoolman's shape.

mod addresses;
mod feed;
mod network;
mod numbers;
mod shape;
mod spools;
mod usage;

use axum::Json;
use axum::Router;
use axum::extract::Request;
use axum::extract::State;
use axum::http::HeaderMap;
use axum::http::StatusCode;
use axum::http::header::ORIGIN;
use axum::middleware::Next;
use axum::middleware::from_fn_with_state;
use axum::response::IntoResponse;
use axum::response::Response;
use axum::routing::any;
use axum::routing::get;
use axum::routing::put;
use serde_json::json;
use std::net::IpAddr;
use uuid::Uuid;

use crate::AppState;
use crate::Failure;

/// The header the proxy sets to the address the request came from, replacing any the caller sent.
pub const CLIENT_ADDRESS: &str = "x-prism3d-client-address";

/// The settings routes for the allowlist, and `/spoolman` behind it.
pub fn routes(state: AppState) -> Router<AppState> {
    let api = Router::new()
        .route(
            "/spoolman/api/v1/spool",
            get(spools::list).fallback(unserved),
        )
        .route(
            "/spoolman/api/v1/spool/{spool_id}",
            get(spools::one).fallback(unserved),
        )
        .route(
            "/spoolman/api/v1/spool/{spool_id}/use",
            put(usage::take).fallback(unserved),
        )
        .route("/spoolman", any(unserved))
        .route("/spoolman/{*rest}", any(unserved))
        .route_layer(from_fn_with_state(state, admitted));
    addresses::routes().merge(api)
}

/// An answer in Spoolman's shape, `{"message": …}`.
fn message(status: StatusCode, text: &str) -> Response {
    (status, Json(json!({ "message": text }))).into_response()
}

/// The caller a request came from, as the proxy reports it, and the allowlist entry that admitted
/// it. The middleware puts it on every request it lets through.
#[derive(Debug, Clone, Copy)]
pub struct Admitted {
    pub caller: IpAddr,
    pub entry: Uuid,
}

/// Lets a request through only from an address on the allowlist, and never from a browser.
async fn admitted(
    State(state): State<AppState>,
    mut request: Request,
    next: Next,
) -> Result<Response, Failure> {
    match admits(&state, request.headers()).await? {
        Some(admitted) => {
            request.extensions_mut().insert(admitted);
            Ok(next.run(request).await)
        }
        None => Ok(message(
            StatusCode::FORBIDDEN,
            "This address may not use the Spoolman-compatible API.",
        )),
    }
}

async fn admits(state: &AppState, headers: &HeaderMap) -> Result<Option<Admitted>, sqlx::Error> {
    if headers.contains_key(ORIGIN) {
        return Ok(None);
    }
    let caller = headers
        .get(CLIENT_ADDRESS)
        .and_then(|value| value.to_str().ok())
        .and_then(network::caller);
    let Some(caller) = caller else {
        return Ok(None);
    };
    let entry = addresses::admits(&state.pool, caller).await?;
    Ok(entry.map(|entry| Admitted { caller, entry }))
}

/// A route of Spoolman's that Prism3D does not serve, or not yet.
async fn unserved() -> Response {
    message(
        StatusCode::NOT_FOUND,
        "Prism3D does not serve this Spoolman route.",
    )
}
