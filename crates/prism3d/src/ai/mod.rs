//! The AI providers (ADR 0027): the server's connections, as many as are needed, which every
//! profile uses and any signed-in profile sets. A saved key is sealed with the deployment's
//! settings key and never sent back to the browser.

mod check;
mod http;
mod key_check;
mod models;
mod provider;
mod reach;
mod store;
mod vault;

pub(crate) use http::routes;
pub use key_check::checked as checked_settings_key;
pub use reach::Endpoints;
pub use reach::Reach;
pub use vault::SettingsKey;
