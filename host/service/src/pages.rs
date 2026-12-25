//! The screens. The built web app is served when it exists; otherwise a plain fallback page.

use axum::Router;
use axum::extract::{Path, RawQuery, Request, State};
use axum::http::{HeaderMap, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{MethodRouter, get};
use prism3d_identity::{Host, error::ApiError, sign_in};
use sign_in::see_other;

/// Mount only Help's home and page addresses. Help decides whether an ID
/// exists; a missing asset must never get the release document instead.
pub fn help_documents<S>(entry: MethodRouter<S>) -> Router<S>
where
    S: Clone + Send + Sync + 'static,
{
    Router::new().route("/help", entry.clone()).route(
        "/help/{app}/{page}",
        entry.route_layer(middleware::from_fn(help_id)),
    )
}

async fn help_id(
    Path((app, page)): Path<(String, String)>,
    request: Request,
    next: Next,
) -> Result<Response, StatusCode> {
    if !slug(&app) || !slug(&page) {
        return Err(StatusCode::NOT_FOUND);
    }
    Ok(next.run(request).await)
}

// The manifest's app ID and the kebab-case page name (ADR 0030).
fn slug(value: &str) -> bool {
    value.starts_with(|c: char| c.is_ascii_lowercase())
        && value.split('-').all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        })
}

pub(crate) fn routes<S>(host: Host, printer_fallback: Option<MethodRouter<S>>) -> Router<S>
where
    S: Clone + Send + Sync + 'static,
{
    let mut documents = Router::new();
    if printer_fallback.is_some() {
        documents = documents
            .route("/timelapses", get(timelapses))
            .route("/plate-check/{id}", get(plate_check))
            .route("/overlay", get(overlay));
    }
    documents.with_state(host.clone()).route(
        "/",
        printer_fallback
            .unwrap_or_else(|| get(|| async { axum::http::StatusCode::NOT_FOUND }))
            .route_layer(middleware::from_fn_with_state(host, home)),
    )
}

async fn timelapses(State(state): State<Host>, headers: HeaderMap) -> Response {
    admin_page(&state, &headers, "/timelapses").await
}

async fn plate_check(
    State(state): State<Host>,
    headers: HeaderMap,
    Path(id): Path<uuid::Uuid>,
) -> Response {
    admin_page(&state, &headers, &format!("/plate-check/{id}")).await
}

async fn admin_page(state: &Host, headers: &HeaderMap, path: &str) -> Response {
    use sign_in::permissions::{Access, current};
    match current(state, headers).await {
        Ok(Some(Access::Admin { .. })) => match &state.web_index {
            Some(index) => Html(index.to_string()).into_response(),
            None => StatusCode::NOT_FOUND.into_response(),
        },
        Ok(Some(Access::Member { .. })) => StatusCode::FORBIDDEN.into_response(),
        Ok(_) => see_other(&format!("/login?next={path}"), None),
        Err(error) => ApiError::internal("admin page access", error).into_response(),
    }
}

/// The document is public, but contains no data. The fragment credential
/// never participates in a login redirect or a page request.
async fn overlay(State(state): State<Host>) -> Response {
    let Some(index) = &state.web_index else {
        return axum::http::StatusCode::NOT_FOUND.into_response();
    };
    (
        [
            ("referrer-policy", "no-referrer"),
            ("x-robots-tag", "noindex, nofollow"),
            ("content-security-policy", "connect-src 'self'; img-src 'self' blob: data:; media-src 'self' blob:; frame-ancestors 'none'; base-uri 'none'; form-action 'none'"),
        ],
        Html(index.to_string()),
    ).into_response()
}

async fn home(State(state): State<Host>, request: Request, next: Next) -> Response {
    match sign_in::admitted(&state, request.headers()).await {
        Ok(true) => {}
        Ok(false) => return see_other("/login?next=/", None),
        Err(status) => return status.into_response(),
    }
    if let Some(index) = &state.web_index {
        return Html(index.to_string()).into_response();
    }
    next.run(request).await
}

pub(super) async fn settings(
    State(state): State<Host>,
    RawQuery(query): RawQuery,
    headers: HeaderMap,
) -> Response {
    if sign_in::current_profile(&state, &headers).await.is_none() {
        return settings_login(query);
    }
    if let Some(index) = &state.web_index {
        return Html(index.to_string()).into_response();
    }
    Html(settings_page()).into_response()
}

fn settings_login(query: Option<String>) -> Response {
    let Some(query) = query.filter(|query| !query.is_empty()) else {
        return see_other("/login?next=/settings", None);
    };
    let next = format!("/settings?{query}");
    see_other(&format!("/login?next={}", urlencoding::encode(&next)), None)
}

fn settings_page() -> String {
    r#"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Settings · Prism3D</title>
</head>
<body>
<main>
<h1>Settings</h1>
<p>Whether sign-in is required is set from the workshop screen. Sign-in providers come from the deployment&#39;s providers file.</p>
</main>
</body>
</html>"#
        .to_string()
}
