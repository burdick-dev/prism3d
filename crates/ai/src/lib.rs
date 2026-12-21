//! The sign-in host owns AI requests and storage (ADR 0027). Nothing is
//! forwarded to another service, including credentials and invoice files.

mod ai;
mod app;

use std::sync::Arc;

use prism3d_identity::{Host, error, sign_in, sign_in::permissions};

pub use ai::{Endpoints, Reach, SettingsKey, key_check};

/// Mount once in the host serving the profile's Settings page.
pub fn routes(host: Host, settings_key: Option<Arc<SettingsKey>>, ai_reach: Reach) -> axum::Router {
    ai::routes().with_state(app::AppState {
        host,
        settings_key,
        ai_reach,
    })
}
