//! Why the service did not start.

use sqlx::migrate::MigrateError;

/// Why the service did not start. The program logs it and stops, and whatever runs the service
/// starts it again.
#[derive(Debug, thiserror::Error)]
pub enum StartError {
    #[error(transparent)]
    Host(#[from] prism3d_host::StartupError),
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[error(transparent)]
    Storage(#[from] prism3d_host::storage::MountError),
    #[error(transparent)]
    DatabaseSetting(#[from] crate::DatabaseSettingError),
    #[error("database connection failed: {0}")]
    Database(#[source] sqlx::Error),
    #[error("database migration failed: {0}")]
    Migration(#[source] MigrateError),
    #[error("Host database connection failed: {0}")]
    HostDatabase(#[source] sqlx::Error),
    #[error("Host database migration failed: {0}")]
    HostMigration(#[source] MigrateError),
    #[error("Host and Filament require separate databases")]
    SharedDatabase,
    #[error("Standalone sign-in requires a local Host database")]
    NotLocalHost,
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
