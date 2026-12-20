use sqlx::PgPool;

mod ai;
mod app;
mod error;
mod home_assistant;
mod pages;
mod printers;
pub mod prusa;
mod sign_in;

pub use ai::Endpoints as AiEndpoints;
pub use ai::Reach as AiReach;
pub use ai::SettingsKey;
pub use ai::checked_settings_key;
pub use app::AppState;
pub use app::router;
pub use app::web_root;
pub use home_assistant::HomeAssistantMonitor;
pub use printers::BambuTrust;
pub use printers::Cameras;
pub use printers::Catalog;
pub use printers::Changes;
pub use printers::Sessions;
pub use printers::resume;
pub use sign_in::Provider;
pub use sign_in::Secrets;
pub use sign_in::permissions;
pub use sign_in::public_origin;
pub use sign_in::read_providers;
pub use sign_in::read_providers_file;
pub use sign_in::session_cookie;
pub use sign_in::setup_code;

/// Applies pending SQL migrations. A failure here must stop startup.
pub async fn migrate(pool: &PgPool) -> Result<(), sqlx::migrate::MigrateError> {
    sqlx::migrate!().run(pool).await?;
    Ok(())
}
