//! Package selection for the inactive, read-only queue.

use std::{env::VarError, path::PathBuf};

use axum::Router;
use prism3d_host::Host;
use production_service::Store;
use uuid::Uuid;

pub(super) struct Config {
    database: Database,
    host_history: Uuid,
}

enum Database {
    Postgres(String),
    Sqlite(PathBuf),
}

#[derive(Debug, thiserror::Error)]
pub(super) enum StartError {
    #[error("WORKFLOW_PROFILE is invalid")]
    Profile,
    #[error("the Production queue requires the Projects bundle")]
    ProjectsMissing,
    #[error("PRISM3D_PRODUCTION_DATABASE_URL must be a PostgreSQL connection URL")]
    DatabaseUrl,
    #[error("PRISM3D_PRODUCTION_SQLITE_PATH must name a Production SQLite file")]
    DatabasePath,
    #[error("PRISM3D_HOST_GRANT_HISTORY must be a non-nil UUID with the workflow")]
    HistoryMissing,
    #[error(transparent)]
    Store(#[from] production_service::StartError),
}

impl Config {
    pub(super) fn from_lookup(
        get: impl Fn(&str) -> Result<String, VarError>,
    ) -> Result<Option<Self>, StartError> {
        match get("WORKFLOW_PROFILE").as_deref() {
            Err(VarError::NotPresent) | Ok("without_workflow") => return Ok(None),
            Ok("with_workflow") => {}
            _ => return Err(StartError::Profile),
        }
        if get("PROJECTS_PROFILE").as_deref() == Ok("without_projects") {
            return Err(StartError::ProjectsMissing);
        }
        let database = match get("PRISM3D_PRODUCTION_DATABASE_URL") {
            Ok(url) if !url.trim().is_empty() => Database::Postgres(url),
            Err(VarError::NotPresent) => match get("PRISM3D_PRODUCTION_SQLITE_PATH") {
                Ok(path) if !path.trim().is_empty() && path != ":memory:" => {
                    Database::Sqlite(path.into())
                }
                Err(VarError::NotPresent) => Database::Sqlite("production.sqlite3".into()),
                _ => return Err(StartError::DatabasePath),
            },
            _ => return Err(StartError::DatabaseUrl),
        };
        let host_history = get("PRISM3D_HOST_GRANT_HISTORY")
            .ok()
            .and_then(|value| Uuid::parse_str(&value).ok())
            .filter(|history| !history.is_nil())
            .ok_or(StartError::HistoryMissing)?;
        Ok(Some(Self {
            database,
            host_history,
        }))
    }

    pub(super) async fn prepare(self) -> Result<Installed, StartError> {
        let store = match self.database {
            Database::Postgres(url) => Store::connect(&url).await?,
            Database::Sqlite(path) => Store::connect_sqlite(&path).await?,
        };
        Ok(Installed {
            store,
            host_history: self.host_history,
        })
    }
}

pub(super) struct Installed {
    store: Store,
    host_history: Uuid,
}

impl Installed {
    pub(super) fn routes(self, host: Host) -> Router {
        prism3d::production_queue(host, self.store, self.host_history)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lookup(settings: &[(&str, &str)]) -> Result<Option<Config>, StartError> {
        Config::from_lookup(|name| {
            settings
                .iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| (*value).to_owned())
                .ok_or(VarError::NotPresent)
        })
    }

    #[test]
    fn registration_still_requires_workflow_projects_and_history() {
        assert!(lookup(&[]).unwrap().is_none());
        assert!(
            lookup(&[("WORKFLOW_PROFILE", "without_workflow")])
                .unwrap()
                .is_none()
        );
        assert!(matches!(
            lookup(&[("WORKFLOW_PROFILE", "unknown")]),
            Err(StartError::Profile)
        ));
        let workflow = ("WORKFLOW_PROFILE", "with_workflow");
        assert!(matches!(
            lookup(&[workflow, ("PROJECTS_PROFILE", "without_projects")]),
            Err(StartError::ProjectsMissing)
        ));
        assert!(matches!(
            lookup(&[
                workflow,
                (
                    "PRISM3D_HOST_GRANT_HISTORY",
                    Uuid::nil().to_string().as_str()
                )
            ]),
            Err(StartError::HistoryMissing)
        ));
    }

    #[test]
    fn a_present_invalid_database_setting_does_not_inherit_a_default() {
        let workflow = ("WORKFLOW_PROFILE", "with_workflow");
        assert!(matches!(
            lookup(&[workflow, ("PRISM3D_PRODUCTION_DATABASE_URL", " ")]),
            Err(StartError::DatabaseUrl)
        ));
        assert!(matches!(
            lookup(&[workflow, ("PRISM3D_PRODUCTION_SQLITE_PATH", ":memory:")]),
            Err(StartError::DatabasePath)
        ));
    }
}
