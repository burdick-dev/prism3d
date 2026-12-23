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
//! `/filament/s/12`, is sent on to its code's, so labels printed then still open the spool.

use std::path::Path;
use std::sync::Arc;

use axum::Router;
use axum::extract::Request;
use axum::extract::State;
use axum::http::header::CACHE_CONTROL;
use axum::http::{HeaderValue, StatusCode};
use axum::middleware;
use axum::middleware::Next;
use axum::response::Redirect;
use axum::response::Response;
use axum::response::{Html, IntoResponse};
use axum::routing::{MethodRouter, get, get_service};
use tower_http::services::ServeFile;
use tower_http::set_header::SetResponseHeaderLayer;

use crate::AppState;
use crate::Failure;

/// Both documents share the same Vite assets. Older builds only have the index;
/// in both cases the marker is required before enabling standalone identity.
pub async fn standalone_index(root: &Path) -> Result<Option<Arc<str>>, String> {
    let index = match standalone_document(root).await {
        Ok(index) => index,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("cannot read Filament index: {error}")),
    };
    let marker = r#"data-filament-host="bundled""#;
    if !index.contains(marker) {
        return Err("FILAMENT_WEB_ROOT needs a Filament build with a host marker".into());
    }
    let standalone = index
        .replacen(marker, r#"data-filament-host="standalone""#, 1)
        .replacen(
            "<title>Filament · Prism3D</title>",
            "<title>Filament by Prism3D</title>",
            1,
        );
    Ok(Some(standalone.into()))
}

async fn standalone_document(root: &Path) -> std::io::Result<String> {
    match tokio::fs::read_to_string(root.join("standalone.html")).await {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            let index = tokio::fs::read_to_string(root.join("index.html")).await?;
            if index.contains(r#"id="prism3d-release""#) {
                return Err(std::io::Error::other("missing standalone release document"));
            }
            Ok(index)
        }
        result => result,
    }
}

pub fn bundled(root: &Path, state: AppState) -> Router<AppState> {
    let page = get_service(ServeFile::new(root.join("index.html"))).layer(
        SetResponseHeaderLayer::overriding(CACHE_CONTROL, HeaderValue::from_static("no-cache")),
    );
    pages(page, state)
}

/// Serve the same entry document for standalone inventory, settings and login.
/// The in-memory index already names the configured host, not the user's role.
pub fn standalone(host: &prism3d_identity::Host, state: AppState) -> Router<AppState> {
    let index = host.web_index.clone();
    let page = get(move || async move {
        index
            .map(|html| Html(html.to_string()))
            .ok_or(StatusCode::NOT_FOUND)
    });
    pages(page.clone(), state).route("/settings", page)
}

pub(super) fn pages(page: MethodRouter<AppState>, state: AppState) -> Router<AppState> {
    Router::new()
        .route("/filament", page.clone())
        .route("/filament/", page.clone())
        .route("/filament/{*page}", page)
        .route_layer(middleware::from_fn_with_state(state, numbered))
}

/// Sends a spool's numbered address on to its code's, with its query. Every code has a letter, so
/// an address of only digits is always a number. Any other address, and the number of a spool
/// deleted since, is the app's.
async fn numbered(
    State(state): State<AppState>,
    request: Request,
    next: Next,
) -> Result<Response, Failure> {
    let Some(number) = spool_number(request.uri().path()) else {
        return Ok(next.run(request).await);
    };
    let code: Option<String> = sqlx::query_scalar("select code from spools where number = $1")
        .bind(number)
        .fetch_optional(&state.pool)
        .await?;
    let Some(code) = code else {
        return Ok(next.run(request).await);
    };
    let query = request
        .uri()
        .query()
        .map(|query| format!("?{query}"))
        .unwrap_or_default();
    let prefix = request
        .extensions()
        .get::<crate::ingress::Prefix>()
        .map_or("", |prefix| prefix.0.as_str());
    Ok(Redirect::temporary(&format!("{prefix}/filament/spools/{code}{query}")).into_response())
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

#[cfg(test)]
mod tests;
