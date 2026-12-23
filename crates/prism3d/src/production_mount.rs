//! Package selection and one-time safety check for the queue cutover.

use axum::Router;
use prism3d_host::Host;
use production_service::Store;
use sqlx::PgPool;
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
    #[error("checking the legacy Production queue failed: {0}")]
    LegacyRead(#[source] sqlx::Error),
    #[error(
        "the legacy Production queue is not empty; keep the workshop database intact. This release does not move existing queue work."
    )]
    LegacyQueue,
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

    /// Read the legacy Workshop tables only at cutover; this is a refusal,
    /// not a read fallback or a migration between owners.
    pub(super) async fn prepare(self, workshop: &PgPool) -> Result<Installed, StartError> {
        require_empty_legacy_queue(workshop).await?;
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

async fn require_empty_legacy_queue(workshop: &PgPool) -> Result<(), StartError> {
    // The workshop migrator has already established these tables. Recognize
    // even an incomplete legacy submission; never discard it as empty.
    let has_work: bool = sqlx::query_scalar("select exists(select from production_submissions)")
        .fetch_one(workshop)
        .await
        .map_err(StartError::LegacyRead)?;
    if has_work {
        return Err(StartError::LegacyQueue);
    }
    Ok(())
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

    #[tokio::test]
    async fn cutover_refuses_legacy_work_without_initializing_the_new_database() {
        let workshop = test_support::postgres().await;
        prism3d::migrate(&workshop.pool).await.unwrap();
        let queue = test_support::postgres().await;
        let config = || {
            Config::from_lookup(|name| match name {
                "WORKFLOW_PROFILE" => Some("with_workflow".into()),
                "PRISM3D_PRODUCTION_DATABASE_URL" => Some(queue.url.clone()),
                "PRISM3D_HOST_GRANT_HISTORY" => Some(Uuid::from_u128(1).to_string()),
                _ => None,
            })
            .unwrap()
            .unwrap()
        };
        sqlx::query(
            "insert into production_submissions(submitter, grant_version, submission_key)
                     values(gen_random_uuid(),1,gen_random_uuid())",
        )
        .execute(&workshop.pool)
        .await
        .unwrap();
        assert!(matches!(
            config().prepare(&workshop.pool).await,
            Err(StartError::LegacyQueue)
        ));
        let initialized = || {
            sqlx::query_scalar::<_, bool>("select to_regclass('public.submissions') is not null")
                .fetch_one(&queue.pool)
        };
        assert!(!initialized().await.unwrap());
        assert_eq!(
            sqlx::query_scalar::<_, i64>("select count(*) from production_submissions")
                .fetch_one(&workshop.pool)
                .await
                .unwrap(),
            1
        );

        sqlx::query("delete from production_submissions")
            .execute(&workshop.pool)
            .await
            .unwrap();
        config().prepare(&workshop.pool).await.unwrap();
        assert!(initialized().await.unwrap());
    }
}
