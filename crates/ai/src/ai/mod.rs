//! Each profile sees its own connections and confirmed, keyless local services.
//! A saved key is sealed with the deployment's settings key and never returned.

mod chatgpt;
mod check;
mod choices;
mod http;
pub mod key_check;
mod models;
mod provider;
mod reach;
mod reading;
mod store;
mod vault;

pub use reach::Endpoints;
pub use reach::Reach;
pub use vault::SettingsKey;

#[cfg(test)]
mod tests;

/// Settings' AI routes: the workshop's provider connections and each person's model choices. No
/// reply is cached.
pub(crate) fn routes() -> axum::Router<crate::app::AppState> {
    http::routes()
        .merge(chatgpt::routes())
        .merge(choices::routes())
        .merge(reading::routes())
        .layer(axum::middleware::map_response(http::no_store))
}
