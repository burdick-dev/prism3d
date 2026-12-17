//! The filament app's build, served at `/filament` on the workshop's origin (ADR 0008).
//!
//! The app routes in the browser, so every page under `/filament` answers with its `index.html`.
//! Only `/filament/assets/` is files, and a missing asset is a 404 rather than the page. Without a
//! build there is no page, and `/filament` answers 404 while the API still works.
//!
//! The page names this build's hashed assets, so a browser must ask again before reusing it: a
//! page kept from before an upgrade would load assets that are gone.
//!
//! A spool's address from before spools had codes, `/filament/spools/12` or a label's short link
//! `/filament/s/12`, is sent on to its code's, so labels printed then still open the spool. So is a
//! place's address from before places had codes, `/filament/places/{id}`.

use std::path::Path;

use axum::Router;
use axum::extract::Request;
use axum::extract::State;
use axum::http::HeaderValue;
use axum::http::header::CACHE_CONTROL;
use axum::middleware;
use axum::middleware::Next;
use axum::response::IntoResponse;
use axum::response::Redirect;
use axum::response::Response;
use axum::routing::get_service;
use tower_http::services::ServeDir;
use tower_http::services::ServeFile;
use tower_http::set_header::SetResponseHeaderLayer;

use crate::AppState;
use crate::Failure;

pub fn routes(root: &Path, state: AppState) -> Router<AppState> {
    let page = get_service(ServeFile::new(root.join("index.html"))).layer(
        SetResponseHeaderLayer::overriding(CACHE_CONTROL, HeaderValue::from_static("no-cache")),
    );
    Router::new()
        .route_service("/filament", page.clone())
        .route_service("/filament/", page.clone())
        .route_service("/filament/{*page}", page)
        .route_layer(middleware::from_fn_with_state(state, old_address))
        .nest_service("/filament/assets", ServeDir::new(root.join("assets")))
}

/// Sends a spool's numbered address, or a place's address by its id, on to its code's, with its
/// query. Every spool code has a letter, so an address of only digits is always a number. Any
/// other address, and one for a spool or place deleted since, is the app's.
async fn old_address(
    State(state): State<AppState>,
    request: Request,
    next: Next,
) -> Result<Response, Failure> {
    let path = request.uri().path();
    let moved = if let Some(number) = spool_number(path) {
        sqlx::query_scalar("select '/filament/spools/' || code from spools where number = $1")
            .bind(number)
            .fetch_optional(&state.pool)
            .await?
    } else if let Some(id) = place_id(path) {
        sqlx::query_scalar("select '/filament/places/' || code from places where id = $1")
            .bind(id)
            .fetch_optional(&state.pool)
            .await?
    } else {
        None
    };
    let Some(moved): Option<String> = moved else {
        return Ok(next.run(request).await);
    };
    let query = request
        .uri()
        .query()
        .map(|query| format!("?{query}"))
        .unwrap_or_default();
    Ok(Redirect::temporary(&format!("{moved}{query}")).into_response())
}

/// The id in `/filament/places/{id}`.
fn place_id(path: &str) -> Option<uuid::Uuid> {
    path.strip_prefix("/filament/places/")?.parse().ok()
}

/// The number in `/filament/spools/12` or `/filament/s/12`.
fn spool_number(path: &str) -> Option<i64> {
    let number = path
        .strip_prefix("/filament/spools/")
        .or_else(|| path.strip_prefix("/filament/s/"))?;
    number
        .bytes()
        .all(|byte| byte.is_ascii_digit())
        .then(|| number.parse().ok())?
}
