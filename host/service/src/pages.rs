//! The screens. The built web app is served when it exists; otherwise a plain fallback page.

use axum::Router;
use axum::extract::{Path, RawQuery, Request, State};
use axum::http::HeaderMap;
use axum::middleware::{self, Next};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{MethodRouter, get};
use prism3d_identity::{Host, error::ApiError, sign_in};
use sign_in::see_other;

pub(super) fn settings_document<S>(host: Host) -> Router<S>
where
    S: Clone + Send + Sync + 'static,
{
    Router::new()
        .route("/settings", get(settings))
        .with_state(host)
}

pub(crate) fn routes<S>(host: Host, workshop_fallback: MethodRouter<S>) -> Router<S>
where
    S: Clone + Send + Sync + 'static,
{
    Router::new()
        .route("/timelapses", get(timelapses))
        .route("/plate-check/{id}", get(plate_check))
        .route("/overlay", get(overlay))
        .with_state(host.clone())
        .merge(settings_document(host.clone()))
        .route(
            "/",
            workshop_fallback.route_layer(middleware::from_fn_with_state(host, home)),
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
    use axum::http::StatusCode;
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

async fn settings(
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
