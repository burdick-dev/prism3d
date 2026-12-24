//! Package selection for the inactive, read-only queue.

use axum::Router;
use prism3d_host::Host;
use production_service::Store;
use uuid::Uuid;

pub(super) struct Config {
    url: String,
    host_history: Uuid,
}

#[derive(Debug, thiserror::Error)]
pub(super) enum StartError {
    #[error("WORKFLOW_PROFILE is invalid")]
    Profile,
    #[error("the Production queue requires the Projects bundle")]
    ProjectsMissing,
    #[error("PRISM3D_PRODUCTION_DATABASE_URL is required with the workflow")]
    DatabaseMissing,
    #[error("PRISM3D_HOST_GRANT_HISTORY must be a non-nil UUID with the workflow")]
    HistoryMissing,
    #[error(transparent)]
    Store(#[from] production_service::StartError),
}

impl Config {
    pub(super) fn from_lookup(
        get: impl Fn(&str) -> Option<String>,
    ) -> Result<Option<Self>, StartError> {
        match get("WORKFLOW_PROFILE").as_deref() {
            None | Some("without_workflow") => return Ok(None),
            Some("with_workflow") => {}
            Some(_) => return Err(StartError::Profile),
        }
        if get("PROJECTS_PROFILE").as_deref() == Some("without_projects") {
            return Err(StartError::ProjectsMissing);
        }
        let url = get("PRISM3D_PRODUCTION_DATABASE_URL")
            .filter(|url| !url.is_empty())
            .ok_or(StartError::DatabaseMissing)?;
        let host_history = get("PRISM3D_HOST_GRANT_HISTORY")
            .and_then(|value| Uuid::parse_str(&value).ok())
            .filter(|history| !history.is_nil())
            .ok_or(StartError::HistoryMissing)?;
        Ok(Some(Self { url, host_history }))
    }

    pub(super) async fn prepare(self) -> Result<Installed, StartError> {
        let store = Store::connect(&self.url).await?;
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

    #[test]
    fn registration_requires_the_full_workflow_and_its_database_and_history() {
        for profile in [None, Some("without_workflow")] {
            assert!(
                Config::from_lookup(|name| (name == "WORKFLOW_PROFILE")
                    .then_some(profile)
                    .flatten()
                    .map(str::to_owned))
                .unwrap()
                .is_none()
            );
        }
        for (projects, url, history) in [
            (
                Some("without_projects"),
                Some("unused"),
                Some(Uuid::from_u128(1)),
            ),
            (None, None, Some(Uuid::from_u128(1))),
            (None, Some("unused"), Some(Uuid::nil())),
        ] {
            assert!(
                Config::from_lookup(|name| match name {
                    "WORKFLOW_PROFILE" => Some("with_workflow".into()),
                    "PROJECTS_PROFILE" => projects.map(str::to_owned),
                    "PRISM3D_PRODUCTION_DATABASE_URL" => url.map(str::to_owned),
                    "PRISM3D_HOST_GRANT_HISTORY" => history.map(|id| id.to_string()),
                    _ => None,
                })
                .is_err()
            );
        }
        assert!(
            Config::from_lookup(|name| (name == "WORKFLOW_PROFILE").then(|| "unknown".into()))
                .is_err()
        );
    }
}
