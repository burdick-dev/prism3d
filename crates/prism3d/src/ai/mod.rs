//! The AI provider (ADR 0027): one server default, set by any signed-in profile, and a profile's
//! own, used for that profile's requests in its place. A saved key is sealed with the deployment's
//! settings key and never sent back to the browser.

mod http;
mod key_check;
mod provider;
mod store;
mod vault;

pub(crate) use http::routes;
pub use key_check::checked as checked_settings_key;
pub use vault::SettingsKey;
