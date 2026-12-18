//! The Spoolman-compatible API at `/spoolman` (ADR 0014), and who may reach it. It uses no sign-in:
//! every request and websocket is checked against the allowlist settings keeps, using the caller's
//! address as the bundled proxy reports it, followed back through the proxies Settings trusts
//! (ADR 0025), and nothing else. A request with an `Origin`
//! header, which only browsers send, is refused whatever its address. Its routes follow the
//! contract in `api/spoolman/`; one it does not serve answers 404 in Spoolman's shape.

mod about;
mod addresses;
mod changing;
mod feed;
mod filaments;
mod form;
mod lifecycle;
mod numbers;
mod shape;
mod spools;
mod tags;
#[cfg(test)]
mod testing;
mod usage;

use axum::Extension;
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
use axum::routing::delete;
use axum::routing::get;
use axum::routing::post;
use axum::routing::put;
use serde_json::json;
use std::net::IpAddr;
use uuid::Uuid;

use crate::AppState;
use crate::Failure;
use crate::caller_address;

/// The settings routes for the allowlist, and `/spoolman` behind it.
pub fn routes(state: AppState) -> Router<AppState> {
    let api = Router::new()
        .route("/spoolman/api/v1/", get(everything).fallback(unserved))
        .route("/spoolman/api/v1/info", get(about::info).fallback(unserved))
        .route(
            "/spoolman/api/v1/health",
            get(about::health).fallback(unserved),
        )
        .route(
            "/spoolman/api/v1/location",
            get(about::locations).fallback(unserved),
        )
        .route(
            "/spoolman/api/v1/field/{entity_type}",
            get(about::fields).fallback(unserved),
        )
        .route(
            "/spoolman/api/v1/setting/{key}",
            get(about::setting).fallback(unserved),
        )
        .route(
            "/spoolman/api/v1/spool",
            get(spools::list).post(lifecycle::add).fallback(unserved),
        )
        .route(
            "/spoolman/api/v1/spool/{spool_id}",
            get(spools::one)
                .patch(changing::change)
                .delete(lifecycle::delete)
                .fallback(unserved),
        )
        .route(
            "/spoolman/api/v1/spool/{spool_id}/use",
            put(usage::take).fallback(unserved),
        )
        .route(
            "/spoolman/api/v1/spool/{spool_id}/measure",
            put(usage::measure).fallback(unserved),
        )
        .route(
            "/spoolman/api/v1/spool/{spool_id}/tag",
            post(tags::link).fallback(unserved),
        )
        .route(
            "/spoolman/api/v1/spool/{spool_id}/tag/{uid}",
            delete(tags::unlink).fallback(unserved),
        )
        .route(
            "/spoolman/api/v1/filament",
            get(filaments::list)
                .post(filaments::kept_filament)
                .fallback(unserved),
        )
        .route(
            "/spoolman/api/v1/filament/{filament_id}",
            get(filaments::one)
                .patch(filaments::kept_filament)
                .delete(filaments::kept_filament_number)
                .fallback(unserved),
        )
        .route(
            "/spoolman/api/v1/vendor",
            get(filaments::vendors)
                .post(filaments::kept_vendor)
                .fallback(unserved),
        )
        .route(
            "/spoolman/api/v1/vendor/{vendor_id}",
            get(filaments::vendor)
                .patch(filaments::kept_vendor)
                .delete(filaments::kept_vendor)
                .fallback(unserved),
        )
        .route("/spoolman", any(unserved))
        .route("/spoolman/{*rest}", any(unserved))
        .route_layer(from_fn_with_state(state, admitted));
    addresses::routes().merge(api)
}

/// An answer in Spoolman's shape, `{"message": …}`.
pub(crate) fn message(status: StatusCode, text: &str) -> Response {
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
    let Some(caller) = caller_address::caller(&state.pool, headers).await? else {
        return Ok(None);
    };
    let entry = addresses::admits(&state.pool, caller).await?;
    Ok(entry.map(|entry| Admitted { caller, entry }))
}

/// The root websocket, for every event; the path serves nothing else.
async fn everything(
    State(state): State<AppState>,
    Extension(admitted): Extension<Admitted>,
    feed::Upgrade(upgrade): feed::Upgrade,
) -> Response {
    match upgrade {
        Some(upgrade) => feed::watch(state, admitted, upgrade, feed::Watched::All).await,
        None => unserved().await,
    }
}

/// A route of Spoolman's that Prism3D does not serve.
async fn unserved() -> Response {
    message(
        StatusCode::NOT_FOUND,
        "Prism3D does not serve this Spoolman route.",
    )
}
