//! Host wiring for the existing bundle. The release still supplies its app
//! routes and the database it has migrated; the Host does not own equipment.

use std::path::Path;
use std::sync::Arc;

use axum::Router;
use axum::http::header;
use axum::routing::{MethodRouter, get};
use prism3d_ai::{Reach, SettingsKey};
use prism3d_home_assistant::HomeAssistantMonitor;
use prism3d_identity::{Host, sign_in};
use tower_http::services::ServeDir;
use tower_http::set_header::SetResponseHeaderLayer;

mod config;
mod pages;
mod release;

pub use config::{BundleConfig, StartupError, web_root};

/// Serve the current release's Settings document only to a verified profile.
pub fn settings_document<S>(host: Host) -> Router<S>
where
    S: Clone + Send + Sync + 'static,
{
    Router::new()
        .route("/settings", get(pages::settings))
        .with_state(host)
}

/// Mount the bundle's shared AI and Home Assistant settings routes.
pub fn settings_routes(
    host: &Host,
    settings_key: Option<Arc<SettingsKey>>,
    ai_reach: Reach,
    home_assistant: HomeAssistantMonitor,
) -> Router {
    prism3d_ai::routes(host.clone(), settings_key, ai_reach).merge(
        prism3d_home_assistant::manual_routes(host.clone(), home_assistant),
    )
}

/// Mount the shell and existing sign-in routes, including the proxy's checks.
/// The root fallback belongs to the app and runs only after workshop admission
/// and only if there is no built shell.
pub fn bundle_routes<S>(
    host: Host,
    web_root: &Path,
    workshop_fallback: MethodRouter<S>,
    app_routes: Router<S>,
) -> Router<S>
where
    S: Clone + Send + Sync + 'static,
{
    pages::routes(host.clone(), workshop_fallback)
        .merge(settings_document(host.clone()))
        .merge(app_routes)
        .merge(release::WorkshopProfile::configured().pages(web_root))
        // The same URL can return different data after a grant or session change.
        .route_layer(SetResponseHeaderLayer::if_not_present(
            header::CACHE_CONTROL,
            header::HeaderValue::from_static("private, no-store"),
        ))
        .route("/health", get(|| async { "ok" }))
        .nest_service("/assets", ServeDir::new(web_root.join("assets")))
        .merge(sign_in::routes(host).with_state(()))
}
