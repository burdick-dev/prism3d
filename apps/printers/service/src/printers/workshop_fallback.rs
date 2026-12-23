//! The no-build workshop view is the only shell fallback that reads printers.

use axum::extract::State;
use axum::response::{Html, IntoResponse, Response};

use crate::app::AppState;
use crate::error::ApiError;

use super::{Printer, list};

pub(crate) async fn workshop_fallback(State(state): State<AppState>) -> Response {
    match list(&state.pool).await {
        Ok(printers) => Html(workshop_page(&printers)).into_response(),
        Err(error) => ApiError::internal("printer list", error).into_response(),
    }
}

/// Shown only when the web app has not been built. Adding a printer needs the built app.
fn workshop_page(printers: &[Printer]) -> String {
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

fn escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}
