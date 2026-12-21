//! The service's shared state and its routes. Each area contributes its own routes; this
//! module only decides which of them need a signed-in caller.

use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::extract::Request;
use axum::extract::State;
use axum::http::StatusCode;
use axum::http::header;
use axum::middleware;
use axum::middleware::Next;
use axum::response::Response;
use axum::routing::get;
use sqlx::PgPool;
use tower_http::set_header::SetResponseHeaderLayer;

use crate::home_assistant;
use crate::pages;
use crate::printers;
use crate::sign_in;

#[derive(Clone)]
pub struct AppState {
    pub pool: PgPool,
    pub session_key: Arc<prism3d_identity::cookie::SessionKey>,
    pub public_url: String,
    /// The identity providers in the deployment's providers file, read at start (ADR 0004).
    pub providers: Arc<Vec<sign_in::Provider>>,
    pub http: reqwest::Client,
    pub sessions: printers::Sessions,
    pub workshop_index: Option<String>,
    pub web_root: std::path::PathBuf,
    pub filaments: Arc<printers::Catalog>,
    pub cameras: printers::Cameras,
    /// The workshop's change streams open on this process (ADR 0020).
    pub changes: printers::Changes,
    pub home_assistant: home_assistant::HomeAssistantMonitor,
    /// Seals personal AI provider keys and Prusa grants.
    pub settings_key: Option<Arc<crate::ai::SettingsKey>>,
    pub prusa: crate::prusa::Connector,
    /// Where AI providers are, and the limits on reaching them.
    pub ai_reach: crate::ai::Reach,
}

pub fn web_root() -> std::path::PathBuf {
    resolve_web_root(
        std::env::var("PRISM3D_WEB_ROOT").ok().as_deref(),
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web/dist"),
    )
}

fn resolve_web_root(configured: Option<&str>, compiled: &std::path::Path) -> std::path::PathBuf {
    if let Some(root) = configured.map(str::trim).filter(|root| !root.is_empty()) {
        return std::path::PathBuf::from(root);
    }
    if compiled.join("index.html").is_file() {
        return compiled.to_path_buf();
    }
    std::path::PathBuf::from("web/dist")
}

pub fn router(state: AppState) -> Router {
    let assets = state.web_root.join("assets");
    // Profile-only routes check the session themselves, regardless of whether the workshop is open.
    let profile_only = printers::profile_preference_routes()
        .merge(crate::ai::routes())
        .merge(crate::production::routes())
        .merge(crate::prusa::routes());
    let open = Router::new()
        .merge(pages::routes())
        .merge(sign_in::login_routes())
        .merge(sign_in::passkey_routes())
        .merge(sign_in::session_routes());
    let equipment = Router::new()
        .merge(home_assistant::routes())
        .merge(home_assistant::climate_routes())
        .merge(printers::routes())
        .route_layer(middleware::from_fn_with_state(
            state.clone(),
            printers::authorize,
        ));
    let signed_in = Router::new()
        .merge(sign_in::settings_routes())
        .merge(sign_in::people_routes())
        .merge(sign_in::device_routes())
        .route_layer(middleware::from_fn_with_state(
            state.clone(),
            require_session,
        ));
    open.merge(profile_only)
        .merge(signed_in)
        .merge(equipment)
        // The same URL can return different data after a grant or session change.
        .route_layer(SetResponseHeaderLayer::if_not_present(
            header::CACHE_CONTROL,
            header::HeaderValue::from_static("private, no-store"),
        ))
        .route("/health", get(health))
        .nest_service("/assets", tower_http::services::ServeDir::new(assets))
        .with_state(state)
}

/// Every API route behind this needs a session while sign-in is required.
async fn require_session(
    State(state): State<AppState>,
    request: Request,
    next: Next,
) -> Result<Response, StatusCode> {
    if !sign_in::admitted(&state, request.headers()).await? {
        return Err(StatusCode::UNAUTHORIZED);
    }
    Ok(next.run(request).await)
}

async fn health() -> &'static str {
    "ok"
}

pub fn see_other(location: &str, set_cookie: Option<String>) -> Response {
    let mut builder = Response::builder()
        .status(StatusCode::SEE_OTHER)
        .header(header::LOCATION, location);
    if let Some(cookie) = set_cookie {
        builder = builder.header(header::SET_COOKIE, cookie);
    }
    builder.body(Body::empty()).expect("redirect")
}

#[cfg(test)]
mod tests {
    #[test]
    fn web_root_uses_the_configured_directory_before_the_compiled_one() {
        let compiled = std::env::temp_dir().join("prism3d-web-root-test");
        let _ = std::fs::remove_dir_all(&compiled);
        std::fs::create_dir_all(&compiled).expect("temp web root");
        std::fs::write(compiled.join("index.html"), "<div id=\"root\"></div>").expect("index");
        assert_eq!(
            super::resolve_web_root(Some("/app/web/dist"), &compiled),
            std::path::PathBuf::from("/app/web/dist")
        );
        assert_eq!(super::resolve_web_root(Some("  "), &compiled), compiled);
        assert_eq!(
            super::resolve_web_root(None, std::path::Path::new("/missing/web/dist")),
            std::path::PathBuf::from("web/dist")
        );
        let _ = std::fs::remove_dir_all(&compiled);
    }
}
