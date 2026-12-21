use std::sync::Arc;

use prism3d_identity::Host;

use crate::{Reach, SettingsKey};

#[derive(Clone)]
pub(crate) struct AppState {
    pub host: Host,
    pub settings_key: Option<Arc<SettingsKey>>,
    pub ai_reach: Reach,
}

// Use the same session, permission checks and database as the local host.
impl std::ops::Deref for AppState {
    type Target = Host;

    fn deref(&self) -> &Host {
        &self.host
    }
}
