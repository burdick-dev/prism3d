//! Sign-in, shared settings and shell routing for a release. The release
//! supplies its app routes and already-migrated database.

use std::path::Path;
use std::sync::Arc;

use axum::Router;
use axum::http::header;
use axum::routing::{MethodRouter, get};
use prism3d_identity::ingress::Ingress;
use sqlx::PgPool;
use tower_http::services::ServeDir;
use tower_http::set_header::SetResponseHeaderLayer;

pub mod admission;
mod config;
mod identity;
mod pages;
mod release;
/// Postgres implementation of the Host's configured source contract.
pub mod source_configuration;

pub use config::{
    BundleConfig, LocalConfig, PreparedLocal, StartupError, prepare_local, read_settings_key,
    web_root,
};
pub use identity::{LocalIdentity, LocalProductionSubmitters};
pub use prism3d_ai::key_check::checked as checked_settings_key;
pub use prism3d_ai::{Reach, SettingsKey};
pub use prism3d_home_assistant::HomeAssistantMonitor;
pub use prism3d_identity::sign_in::routes as sign_in_routes;
pub use prism3d_identity::{Host, Product};
pub use release::WorkshopProfile;
pub use source_configuration::PostgresSourceConfiguration;

/// Serve the current release's Settings document only to a verified profile.
pub fn settings_document<S>(host: Host) -> Router<S>
where
    S: Clone + Send + Sync + 'static,
{
    Router::new()
        .route("/settings", get(pages::settings))
        .with_state(host)
}

/// Mount the local Host's shared AI and Home Assistant settings routes.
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

/// Mount settings for the Supervisor listener, behind its verified ingress gate.
///
/// # Errors
/// Returns the database error if the Supervisor sensor source cannot be prepared.
pub async fn supervisor_settings_routes(
    pool: PgPool,
    ingress: Ingress,
    settings_key: Option<Arc<SettingsKey>>,
    ai_reach: Reach,
) -> Result<Router, sqlx::Error> {
    let sensors = prism3d_home_assistant::supervisor_routes(pool.clone(), ingress).await?;
    Ok(prism3d_ai::ingress_routes(pool, settings_key, ai_reach).merge(sensors))
}

/// Mount the Host's shell, health and sign-in routes without any app installed.
pub fn host_routes(host: Host, web_root: &Path) -> Router {
    bundle_routes(host, web_root, None, Router::new())
}

/// Mount the shell, the proxy's sign-in checks and the release's installed apps.
/// A printer fallback also registers the printer document routes. The fallback
/// runs only after workshop admission and only if there is no built shell.
pub fn bundle_routes<S>(
    host: Host,
    web_root: &Path,
    workshop: Option<(WorkshopProfile, MethodRouter<S>)>,
    app_routes: Router<S>,
) -> Router<S>
where
    S: Clone + Send + Sync + 'static,
{
    let (app_documents, printer_fallback) = workshop.map_or_else(
        || (Router::new(), None),
        |(profile, fallback)| (profile.pages(&host, web_root), Some(fallback)),
    );
    pages::routes(host.clone(), printer_fallback)
        .merge(settings_document(host.clone()))
        .merge(app_routes)
        .merge(app_documents)
        // The same URL can return different data after a grant or session change.
        .route_layer(SetResponseHeaderLayer::if_not_present(
            header::CACHE_CONTROL,
            header::HeaderValue::from_static("private, no-store"),
        ))
        .route("/health", get(|| async { "ok" }))
        .nest_service("/assets", ServeDir::new(web_root.join("assets")))
        .merge(sign_in_routes(host).with_state(()))
}
