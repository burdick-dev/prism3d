//! Host selection is independent of the installed apps' database settings.

use std::{
    env,
    path::{Path, PathBuf},
};

use prism3d_host_db::Pool;

use super::StartupError;

const DEFAULT_SQLITE_PATH: &str = "host.sqlite3";

/// A configured Host PostgreSQL URL opts in; only absence selects SQLite.
pub struct HostDatabaseConfig {
    postgres_url: Option<String>,
    sqlite_path: PathBuf,
}

impl HostDatabaseConfig {
    pub fn from_env() -> Result<Self, StartupError> {
        Self::read(|name| env::var(name))
    }

    pub fn from_lookup(lookup: impl Fn(&str) -> Option<String>) -> Result<Self, StartupError> {
        Self::read(|name| lookup(name).ok_or(env::VarError::NotPresent))
    }

    pub fn read(
        lookup: impl Fn(&str) -> Result<String, env::VarError>,
    ) -> Result<Self, StartupError> {
        let postgres_url = match lookup("DATABASE_URL") {
            Ok(url) if postgres_scheme(&url) => Some(url),
            Err(env::VarError::NotPresent) => None,
            // Do not print malformed values: they may contain credentials.
            _ => return Err(StartupError::DatabaseUrl),
        };
        let sqlite_path = if postgres_url.is_some() {
            DEFAULT_SQLITE_PATH.into()
        } else {
            match lookup("PRISM3D_HOST_SQLITE_PATH") {
                Ok(path) if !path.trim().is_empty() && path != ":memory:" => path.into(),
                Err(env::VarError::NotPresent) => DEFAULT_SQLITE_PATH.into(),
                _ => return Err(StartupError::DatabasePath),
            }
        };
        Ok(Self {
            postgres_url,
            sqlite_path,
        })
    }

    pub fn postgres_url(&self) -> Option<&str> {
        self.postgres_url.as_deref()
    }

    pub fn sqlite_path(&self) -> &Path {
        &self.sqlite_path
    }

    pub async fn connect(&self) -> sqlx::Result<Pool> {
        Pool::connect(self.postgres_url(), self.sqlite_path()).await
    }

    pub async fn connect_existing(&self) -> sqlx::Result<Pool> {
        Pool::connect_existing(self.postgres_url(), self.sqlite_path()).await
    }
}

fn postgres_scheme(url: &str) -> bool {
    // SQLx's PostgreSQL parser accepts other URI schemes and may try the
    // process's default libpq destination instead of rejecting the opt-in.
    url.trim_start().split_once(':').is_some_and(|(scheme, _)| {
        scheme.eq_ignore_ascii_case("postgres") || scheme.eq_ignore_ascii_case("postgresql")
    })
}
