//! Only the workshop mounts printer controls. The connection is shared with standalone hosts.

mod power;

pub use prism3d_home_assistant::HomeAssistantMonitor;
use prism3d_home_assistant::{client, devices, http, store};

pub(crate) use power::routes;
