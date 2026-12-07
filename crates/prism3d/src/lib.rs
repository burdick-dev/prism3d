use sqlx::PgPool;

mod models;
mod moonraker;
mod printers;
mod sign_in;

pub use printers::Sessions;
pub use printers::resume;

pub use sign_in::AppState;
pub use sign_in::NewProvider;
pub use sign_in::bootstrap_provider;
pub use sign_in::presets;
pub use sign_in::public_origin;
pub use sign_in::router;
pub use sign_in::session_cookie;
pub use sign_in::web_root;

/// Applies pending SQL migrations. A failure here must stop startup.
pub async fn migrate(pool: &PgPool) -> Result<(), sqlx::migrate::MigrateError> {
    sqlx::migrate!().run(pool).await?;
    Ok(())
}
