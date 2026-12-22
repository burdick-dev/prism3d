//! The service's shared state and its routes. Each area contributes its own routes; this
//! module only decides which of them need a signed-in caller.

use std::sync::Arc;

use axum::Router;
use axum::http::header;
use axum::middleware;
use axum::routing::get;
use prism3d_identity::Host;
use tower_http::set_header::SetResponseHeaderLayer;

use crate::home_assistant;
use crate::pages;
use crate::printers;
use crate::sign_in;

#[derive(Clone)]
pub struct AppState {
    pub host: Host,
    pub sessions: printers::Sessions,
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

// Workshop operations use the same database and HTTP client as sign-in.
impl std::ops::Deref for AppState {
    type Target = Host;

    fn deref(&self) -> &Host {
        &self.host
    }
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
    let ai = prism3d_ai::routes(
        state.host.clone(),
        state.settings_key.clone(),
        state.ai_reach.clone(),
    );
    let profile_only = printers::profile_preference_routes()
        .merge(ai.with_state(()))
        .merge(crate::production::routes())
        .merge(crate::prusa::routes());
    let equipment = Router::new()
        .merge(home_assistant::routes())
        .merge(printers::routes())
        .route_layer(middleware::from_fn_with_state(
            state.clone(),
            printers::authorize,
        ));
    let identity = sign_in::routes(state.host.clone());
    pages::routes()
        .merge(profile_only)
        .merge(equipment)
        // Overlay links carry their own narrow grant, never workshop credentials.
        .merge(printers::overlay_routes())
        .merge(
            prism3d_home_assistant::manual_routes(state.host.clone(), state.home_assistant.clone())
                .with_state(()),
        )
        // The same URL can return different data after a grant or session change.
        .route_layer(SetResponseHeaderLayer::if_not_present(
            header::CACHE_CONTROL,
            header::HeaderValue::from_static("private, no-store"),
        ))
        .route("/health", get(health))
        .nest_service("/assets", tower_http::services::ServeDir::new(assets))
        .with_state(state)
        .merge(identity)
}

async fn health() -> &'static str {
    "ok"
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
