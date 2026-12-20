//! The AI providers (ADR 0027): the server's connections, as many as are needed, which every
//! profile uses and any signed-in profile sets. A saved key is sealed with the deployment's
//! settings key and never sent back to the browser.

mod chatgpt;
mod check;
mod choices;
mod http;
pub(crate) mod key_check;
mod models;
mod provider;
mod reach;
mod reading;
mod store;
mod vault;

pub use key_check::checked as checked_settings_key;
pub use reach::Endpoints;
pub use reach::Reach;
pub use vault::SettingsKey;

/// Settings' AI routes: the workshop's provider connections and each person's model choices. No
/// reply is cached.
pub(crate) fn routes() -> axum::Router<crate::app::AppState> {
    http::routes()
        .merge(chatgpt::routes())
        .merge(choices::routes())
        .merge(reading::routes())
        .layer(axum::middleware::map_response(http::no_store))
}
