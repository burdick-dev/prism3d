//! Workshop configuration for the Machines owner, independent of Host.

use std::{env, path::PathBuf};

use printer_service::database::{MigrationError, Pool};

const POSTGRES_URL: &str = "PRISM3D_MACHINES_DATABASE_URL";
const SQLITE_PATH: &str = "PRISM3D_MACHINES_SQLITE_PATH";
const DEFAULT_SQLITE_PATH: &str = "machines.sqlite3";

pub(super) struct Config {
    postgres_url: Option<String>,
    sqlite_path: PathBuf,
}

#[derive(Debug, thiserror::Error)]
pub(super) enum Error {
    #[error("{POSTGRES_URL} must be a PostgreSQL connection URL")]
    Url,
    #[error("{SQLITE_PATH} must name a persistent Machines database file")]
    Path,
    #[error("Machines database connection failed")]
    Connect(#[source] sqlx::Error),
    #[error("Machines database migration failed: {0}")]
    Migrate(#[from] MigrationError),
}

impl Config {
    pub(super) fn from_env() -> Result<Self, Error> {
        Self::read(|name| env::var(name))
    }

    fn read(get: impl Fn(&str) -> Result<String, env::VarError>) -> Result<Self, Error> {
        let postgres_url = match get(POSTGRES_URL) {
            Ok(url) if postgres_scheme(&url) => Some(url),
            Err(env::VarError::NotPresent) => None,
            // A blank, non-Unicode or non-Postgres opt-in is not an absent setting.
            _ => return Err(Error::Url),
        };
        let sqlite_path = if postgres_url.is_some() {
            DEFAULT_SQLITE_PATH.into()
        } else {
            match get(SQLITE_PATH) {
                Ok(path) if !path.trim().is_empty() && path != ":memory:" => path.into(),
                Err(env::VarError::NotPresent) => DEFAULT_SQLITE_PATH.into(),
                _ => return Err(Error::Path),
            }
        };
        Ok(Self {
            postgres_url,
            sqlite_path,
        })
    }

    pub(super) async fn prepare(self) -> Result<Pool, Error> {
        let pool = Pool::connect(self.postgres_url.as_deref(), &self.sqlite_path)
            .await
            .map_err(Error::Connect)?;
        pool.migrate().await?;
        Ok(pool)
    }
}

fn postgres_scheme(url: &str) -> bool {
    // SQLx can interpret a different URI scheme as a connection to defaults.
    url.split_once("://").is_some_and(|(scheme, rest)| {
        !rest.trim().is_empty()
            && (scheme.eq_ignore_ascii_case("postgres")
                || scheme.eq_ignore_ascii_case("postgresql"))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_absent_postgres_url_selects_the_local_database() {
        let config = Config::read(|_| Err(env::VarError::NotPresent)).unwrap();
        assert_eq!(config.postgres_url, None);
        assert_eq!(config.sqlite_path, PathBuf::from("machines.sqlite3"));

        for url in ["", " ", "sqlite://other.sqlite3", "postgres://"] {
            assert!(matches!(
                Config::read(|name| (name == POSTGRES_URL)
                    .then(|| url.to_owned())
                    .ok_or(env::VarError::NotPresent)),
                Err(Error::Url)
            ));
        }
    }

    #[test]
    fn host_settings_do_not_select_the_machines_engine_or_file() {
        let config = Config::read(|name| match name {
            "DATABASE_URL" => Ok("postgres://localhost/host".into()),
            SQLITE_PATH => Ok("private/printers.sqlite3".into()),
            _ => Err(env::VarError::NotPresent),
        })
        .unwrap();
        assert_eq!(config.postgres_url, None);
        assert_eq!(
            config.sqlite_path,
            PathBuf::from("private/printers.sqlite3")
        );
    }

    #[test]
    fn postgres_opt_in_does_not_consult_a_local_path() {
        let config = Config::read(|name| match name {
            POSTGRES_URL => Ok("postgresql://localhost/machines".into()),
            SQLITE_PATH => panic!("the unused file must not be consulted"),
            _ => Err(env::VarError::NotPresent),
        })
        .unwrap();
        assert_eq!(
            config.postgres_url.as_deref(),
            Some("postgresql://localhost/machines")
        );
    }

    #[test]
    fn a_configured_local_path_must_name_a_persistent_file() {
        for path in ["", ":memory:"] {
            assert!(matches!(
                Config::read(|name| (name == SQLITE_PATH)
                    .then(|| path.to_owned())
                    .ok_or(env::VarError::NotPresent)),
                Err(Error::Path)
            ));
        }
    }
}
