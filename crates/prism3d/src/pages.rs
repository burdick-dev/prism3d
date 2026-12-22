//! The screens. The built web app is served when it exists; otherwise a plain fallback page.

use axum::Router;
use axum::extract::{Path, RawQuery, State};
use axum::http::HeaderMap;
use axum::response::Html;
use axum::response::IntoResponse;
use axum::response::Response;
use axum::routing::get;

use crate::app::AppState;
use crate::error::ApiError;
use crate::printers;
use crate::sign_in;
use crate::sign_in::see_other;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/", get(home))
        .route("/settings", get(settings))
        .route("/timelapses", get(timelapses))
        .route("/plate-check/{id}", get(plate_check))
        .route("/overlay", get(overlay))
}

async fn timelapses(State(state): State<AppState>, headers: HeaderMap) -> Response {
    admin_page(&state, &headers, "/timelapses").await
}

async fn plate_check(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<uuid::Uuid>,
) -> Response {
    admin_page(&state, &headers, &format!("/plate-check/{id}")).await
}

async fn admin_page(state: &AppState, headers: &HeaderMap, path: &str) -> Response {
    use crate::permissions::{Access, current};
    use axum::http::StatusCode;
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
async fn overlay(State(state): State<AppState>) -> Response {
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

async fn home(State(state): State<AppState>, headers: HeaderMap) -> Response {
    match sign_in::admitted(&state, &headers).await {
        Ok(true) => {}
        Ok(false) => return see_other("/login?next=/", None),
        Err(status) => return status.into_response(),
    }
    if let Some(index) = &state.web_index {
        return Html(index.to_string()).into_response();
    }
    match printers::list(&state.pool).await {
        Ok(printers) => Html(workshop_page(&printers)).into_response(),
        Err(error) => ApiError::internal("printer list", error).into_response(),
    }
}

async fn settings(
    State(state): State<AppState>,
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

/// Shown only when the web app has not been built. Adding a printer needs the built app.
fn workshop_page(printers: &[printers::Printer]) -> String {
    let message = "<p>Build the web app (<code>bun run build</code> in <code>web/</code>) to add printers.</p>";
    let cards = if printers.is_empty() {
        "<p>No printers connected.</p>".to_string()
    } else {
        printers
            .iter()
            .map(|printer| {
                let status = printer.status.as_deref().unwrap_or("unknown");
                let job = match (&printer.job_name, &printer.job_state) {
                    (Some(name), Some(state)) if !name.is_empty() => {
                        format!("{name} ({state})")
                    }
                    _ => "No job".to_string(),
                };
                format!(
                    "<article><h2>{}</h2><p>{}</p></article>",
                    escape(&printer.name),
                    escape(&format!("{status} · {job}"))
                )
            })
            .collect::<Vec<_>>()
            .join("")
    };
    format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Prism3D</title>
<style>
  :root {{ color-scheme: light dark; }}
  body {{ margin: 0; min-height: 100vh; font: 16px/1.45 ui-sans-serif, system-ui, sans-serif;
    background: #f3f0e8; color: #1d1a16; }}
  main {{ width: min(36rem, calc(100% - 2rem)); margin: 2rem auto; }}
  h1 {{ font-size: 1.5rem; margin: 0 0 0.5rem; }}
  form {{ display: grid; gap: 0.5rem; margin: 1rem 0 1.5rem; }}
  input {{ padding: 0.6rem 0.7rem; border-radius: 0.5rem; border: 1px solid #c8c1b4; }}
  button {{ padding: 0.7rem 1rem; border: 0; border-radius: 0.7rem; background: #1d1a16; color: #f7f4ee; }}
  article {{ padding: 0.8rem 0; border-top: 1px solid #ddd6c8; }}
  .error {{ color: #8d2f2a; }}
  @media (prefers-color-scheme: dark) {{
    body {{ background: #161411; color: #f3f0e8; }}
    input {{ background: #221f1b; color: #f3f0e8; border-color: #3a342c; }}
    button {{ background: #f3f0e8; color: #161411; }}
    .error {{ color: #ffb4ab; }}
  }}
</style>
</head>
<body>
<main>
  <h1>Prism3D</h1>
  {message}
  {cards}
</main>
</body>
</html>"#
    )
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

fn escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}
