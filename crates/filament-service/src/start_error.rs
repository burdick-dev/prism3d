//! Why the service did not start.

use sqlx::migrate::MigrateError;

/// Why the service did not start. The program logs it and stops, and whatever runs the service
/// starts it again.
#[derive(Debug, thiserror::Error)]
pub enum StartError {
    #[error("PRISM3D_SESSION_KEY must be base64 for at least 32 bytes")]
    SessionKey,
    /// What is wrong with the providers file, as sign-in says it.
    #[error("{0}")]
    Providers(String),
    /// What is wrong with the settings key or with replacing it, as its reader says it.
    #[error("{0}")]
    SettingsKey(String),
    #[error("database connection failed: {0}")]
    Database(#[source] sqlx::Error),
    #[error("database migration failed: {0}")]
    Migration(#[source] MigrateError),
    #[error("bind failed: {0}")]
    Bind(#[source] std::io::Error),
    #[error("server failed: {0}")]
    Serving(#[source] std::io::Error),
    #[error("listening for changes failed: {0}")]
    Listening(#[source] sqlx::Error),
    #[error("cannot read Filament index: {0}")]
    Index(#[source] std::io::Error),
    /// The build is older than the host marker a standalone page is made from.
    #[error("FILAMENT_WEB_ROOT needs a Filament build with a host marker")]
    Unmarked,
    /// Any other refusal, in the words the program logs.
    #[error("{0}")]
    Refused(String),
}

/// For `map_err`: logs why the database refused a read the program needs, and gives `refusal`,
/// the words the program stops with.
pub(crate) fn unread(refusal: &'static str) -> impl FnOnce(sqlx::Error) -> &'static str {
    move |error| {
        tracing::error!(%error, "the database refused: {refusal}");
        refusal
    }
}

impl From<String> for StartError {
    fn from(refusal: String) -> Self {
        Self::Refused(refusal)
    }
}

impl From<&str> for StartError {
    fn from(refusal: &str) -> Self {
        Self::Refused(refusal.to_string())
    }
}
