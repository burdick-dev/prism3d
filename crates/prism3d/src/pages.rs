//! The screens. The built web app is served when it exists; otherwise a plain fallback page.

use axum::Router;
use axum::extract::{RawQuery, State};
use axum::http::HeaderMap;
use axum::response::Html;
use axum::response::IntoResponse;
use axum::response::Response;
use axum::routing::get;
use uuid::Uuid;

use crate::app::AppState;
use crate::app::see_other;
use crate::error::ApiError;
use crate::printers;
use crate::sign_in;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/", get(home))
        .route("/settings", get(settings))
}

async fn home(State(state): State<AppState>, headers: HeaderMap) -> Response {
    match sign_in::admitted(&state, &headers).await {
        Ok(true) => {}
        Ok(false) => return see_other("/login?next=/", None),
        Err(status) => return status.into_response(),
    }
    if let Some(index) = state.workshop_index.clone() {
        return Html(index).into_response();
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
    match sign_in::admitted(&state, &headers).await {
        Ok(true) => {}
        Ok(false) => return settings_login(query),
        Err(status) => return status.into_response(),
    }
    if let Some(index) = state.workshop_index.clone() {
        return Html(index).into_response();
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
                    "<article><h2>{}</h2><p>{}</p><p>{}</p></article>",
                    escape(&printer.name),
                    escape(&printer.address),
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

// Only fixed text goes into the HTML, never the caller's return address.
fn login_intro(next: &str) -> &'static str {
    let path = next.split(['?', '#']).next().unwrap_or_default();
    let mut parts = path.trim_matches('/').split('/');
    match (parts.next(), parts.next()) {
        (Some("workspace"), _) | (Some("projects"), Some("workspace")) => {
            "Workspace requires sign-in, even when the rest of the workshop is open."
        }
        (Some("library" | "projects"), _) => {
            "Library requires sign-in, even when the rest of the workshop is open."
        }
        _ => "Sign in to the workshop.",
    }
}

/// React replaces the initial content of #root. A failed script download
/// should leave a useful sign-in page rather than an empty document.
pub fn login_shell(index: &str, next: &str) -> String {
    let root = r#"<div id="root">"#;
    let intro = login_intro(next);
    let fallback = format!(
        r#"{root}<div class="gate"><main class="gate-card">
        <h1>Sign in</h1><p>{intro}</p>
        <p>If the sign-in options don't appear, reload this page with JavaScript enabled.</p>
        <a href="/">Back to workshop</a></main></div>"#
    );
    index.replacen(root, &fallback, 1)
}

pub fn login_page(providers: &[(Uuid, String)], error: Option<&str>, next: &str) -> String {
    let intro = login_intro(next);
    let next = urlencoding::encode(next);
    let message = match error {
        Some("denied") => "<p class=\"error\">The provider did not sign you in.</p>",
        Some("unavailable") => "<p class=\"error\">The provider could not be reached.</p>",
        Some("unknown") => {
            "<p class=\"error\">That account is not part of this workshop. Ask someone in it for an \
             invite code, and enter it in the web app.</p>"
        }
        Some("setup") => {
            "<p class=\"error\">No one has signed in yet. Setting the workshop up with its setup \
             code needs the web app, and this server was started without it.</p>"
        }
        _ => "",
    };
    let links = if error == Some("setup") {
        String::new()
    } else if providers.is_empty() {
        "<p>No identity providers are enabled.</p>".to_string()
    } else {
        providers
            .iter()
            .map(|(id, name)| {
                format!(
                    "<a href=\"/login/start?provider={id}&next={next}\">{name}</a>",
                    name = escape(name)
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
<title>Sign in · Prism3D</title>
<style>
  :root {{ color-scheme: light dark; }}
  body {{ margin: 0; min-height: 100vh; display: grid; place-items: center;
    font: 16px/1.45 ui-sans-serif, system-ui, sans-serif; background: #f3f0e8; color: #1d1a16; }}
  main {{ width: min(24rem, calc(100% - 2rem)); }}
  h1 {{ font-size: 1.5rem; font-weight: 650; margin: 0 0 0.35rem; }}
  .lede {{ margin: 0 0 1.25rem; color: #5e584e; }}
  a {{ display: block; margin: 0.5rem 0; padding: 0.75rem 1rem; border-radius: 0.7rem;
    background: #1d1a16; color: #f7f4ee; text-align: center; text-decoration: none; }}
  .error {{ margin: 0 0 1rem; color: #8d2f2a; }}
  @media (prefers-color-scheme: dark) {{
    body {{ background: #161411; color: #f3f0e8; }}
    .lede {{ color: #b7b0a4; }}
    .error {{ color: #ffb4ab; }}
    a {{ background: #f3f0e8; color: #161411; }}
  }}
</style>
</head>
<body>
<main>
  <h1>Prism3D</h1>
  <p class="lede">{intro}</p>
  {message}
  {links}
</main>
</body>
</html>"#
    )
}

fn escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}
