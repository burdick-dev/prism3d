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
use axum::http::{HeaderName, HeaderValue, StatusCode};
use axum::middleware;
use axum::middleware::Next;
use axum::response::Redirect;
use axum::response::Response;
use axum::response::{Html, IntoResponse};
use axum::routing::{MethodRouter, get, get_service};
use sea_query::{Expr, ExprTrait, PostgresQueryBuilder, Query};
use sea_query_sqlx::SqlxBinder;
use sqlx::AssertSqlSafe;
use tower_http::services::ServeFile;
use tower_http::set_header::SetResponseHeaderLayer;

use crate::AppState;
use crate::Failure;
use crate::StartError;

mod document;

/// Both documents share the same Vite assets. Older builds only have the index;
/// in both cases the marker is required before enabling standalone identity.
///
/// # Errors
///
/// An unreadable build or one with no host marker cannot be served in standalone mode.
pub async fn standalone_index(root: &Path) -> Result<Option<Arc<str>>, StartError> {
    let index = match document::standalone(root).await {
        Ok(index) => index,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(StartError::Index(error)),
    };
    let marker = r#"data-filament-host="bundled""#;
    if !index.contains(marker) {
        return Err(StartError::Unmarked);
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

pub fn bundled(root: &Path, state: AppState) -> Router<AppState> {
    bundle_document(root, state, "index.html")
}

pub fn bundle_document(root: &Path, state: AppState, document: &'static str) -> Router<AppState> {
    let page = get_service(ServeFile::new(root.join(document))).layer(
        SetResponseHeaderLayer::overriding(CACHE_CONTROL, HeaderValue::from_static("no-cache")),
    );
    pages(page, state).layer(SetResponseHeaderLayer::overriding(
        HeaderName::from_static("x-prism3d-document"),
        HeaderValue::from_static("host"),
    ))
}

/// The built inventory entry, also used for Settings and login in this release.
pub fn standalone_document(index: Option<Arc<str>>) -> MethodRouter<AppState> {
    get(move || async move {
        index
            .map(|html| Html(html.to_string()))
            .ok_or(StatusCode::NOT_FOUND)
    })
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
    let (sql, args) = Query::select()
        .column("code")
        .from("spools")
        .and_where(Expr::col("number").eq(number))
        .build_sqlx(PostgresQueryBuilder);
    let code: Option<String> = sqlx::query_scalar_with(AssertSqlSafe(sql), args)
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
