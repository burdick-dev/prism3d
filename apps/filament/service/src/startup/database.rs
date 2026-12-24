use std::{
    env::VarError,
    path::{Path, PathBuf},
};

use crate::{StartError, database::Pool};

const POSTGRES_URL: &str = "PRISM3D_FILAMENT_DATABASE_URL";
const SQLITE_PATH: &str = "PRISM3D_FILAMENT_SQLITE_PATH";

/// SQLite owner database, relative to the service's working directory by default.
pub const DEFAULT_SQLITE_PATH: &str = "filament.sqlite3";

/// The inventory owner's database, independent of Host.
#[derive(PartialEq, Eq)]
pub enum DatabaseConfig {
    Postgres(String),
    Sqlite(PathBuf),
}

impl std::fmt::Debug for DatabaseConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Postgres(_) => f.write_str("Postgres([redacted])"),
            Self::Sqlite(path) => f.debug_tuple("Sqlite").field(path).finish(),
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum DatabaseSettingError {
    #[error("{POSTGRES_URL} must be a PostgreSQL connection URL")]
    Url,
    #[error("{SQLITE_PATH} must name a persistent Filament database file")]
    Path,
}

impl DatabaseConfig {
    /// An absent URL selects the local file; a present but invalid URL is refused.
    ///
    /// # Errors
    /// Returns the invalid setting without exposing a connection credential.
    pub fn read(
        get: impl Fn(&str) -> Result<String, VarError>,
    ) -> Result<Self, DatabaseSettingError> {
        match get(POSTGRES_URL) {
            Ok(url) if postgres_url(&url) => Ok(Self::Postgres(url)),
            Err(VarError::NotPresent) => match get(SQLITE_PATH) {
                Ok(path) if !path.trim().is_empty() && path != ":memory:" => {
                    Ok(Self::Sqlite(path.into()))
                }
                Err(VarError::NotPresent) => Ok(Self::Sqlite(DEFAULT_SQLITE_PATH.into())),
                _ => Err(DatabaseSettingError::Path),
            },
            _ => Err(DatabaseSettingError::Url),
        }
    }

    /// Initialize only the selected engine without starting a listener.
    ///
    /// # Errors
    /// Returns the selected engine's connection or migration failure.
    pub async fn open(&self) -> Result<Pool, StartError> {
        let pool = match self {
            Self::Postgres(url) => Pool::connect(Some(url), Path::new(DEFAULT_SQLITE_PATH)).await,
            Self::Sqlite(path) => Pool::connect(None, path).await,
        }
        .map_err(StartError::Database)?;
        pool.migrate().await.map_err(StartError::Migration)?;
        tracing::info!(engine = ?pool.engine(), "Filament owner database ready");
        Ok(pool)
    }
}

fn postgres_url(value: &str) -> bool {
    url::Url::parse(value).is_ok_and(|url| {
        matches!(url.scheme(), "postgres" | "postgresql")
            && (url.host().is_some()
                || url
                    .query_pairs()
                    .any(|(key, value)| key == "host" && !value.is_empty()))
    })
}
