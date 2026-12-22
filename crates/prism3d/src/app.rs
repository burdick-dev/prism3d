//! Compose the bundle's app routes with the Host. The deployed bundle still
//! shares a pool and HTTP client until its consumers move to contracts.

use std::sync::Arc;

use axum::Router;
use axum::middleware;
use axum::routing::get;
use printer_service::Catalog;
use prism3d_identity::Host;

use crate::home_assistant;
use crate::printers;

#[derive(Clone)]
pub struct AppState {
    pub host: Host,
    pub sessions: printers::Sessions,
    pub web_root: std::path::PathBuf,
    pub filaments: Arc<Catalog>,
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

pub fn router(state: AppState) -> Router {
    let settings = prism3d_host::settings_routes(
        &state.host,
        state.settings_key.clone(),
        state.ai_reach.clone(),
        state.home_assistant.clone(),
    );
    // Profile-only routes check the session themselves, regardless of whether the workshop is open.
    let profile_only = printer_service::profile_preference_routes(state.host.clone())
        .with_state(())
        .merge(crate::production::routes())
        .merge(crate::prusa::routes());
    let equipment = Router::new()
        .merge(home_assistant::routes())
        .merge(printers::routes())
        .route_layer(middleware::from_fn_with_state(
            state.clone(),
            printers::authorize,
        ));
    let apps = profile_only
        .merge(equipment)
        // Overlay links carry their own narrow grant, never workshop credentials.
        .merge(printers::overlay_routes())
        .merge(settings.with_state(()));
    prism3d_host::bundle_routes(
        state.host.clone(),
        &state.web_root,
        get(printers::workshop_fallback),
        apps,
    )
    .with_state(state)
}
