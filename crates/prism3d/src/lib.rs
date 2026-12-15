use sqlx::PgPool;

mod app;
mod error;
mod home_assistant;
mod pages;
mod printers;
mod sign_in;

pub use app::AppState;
pub use app::router;
pub use app::web_root;
pub use printers::Cameras;
pub use printers::Catalog;
pub use printers::Changes;
pub use printers::Sessions;
pub use printers::resume;
pub use sign_in::NewProvider;
pub use sign_in::bootstrap_provider;
pub use sign_in::presets;
pub use sign_in::public_origin;
pub use sign_in::session_cookie;
pub use sign_in::setup_code;

/// Applies pending SQL migrations. A failure here must stop startup.
pub async fn migrate(pool: &PgPool) -> Result<(), sqlx::migrate::MigrateError> {
    sqlx::migrate!().run(pool).await?;
    Ok(())
}
