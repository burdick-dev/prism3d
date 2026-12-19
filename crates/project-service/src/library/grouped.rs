//! A single reviewed selection publishes one generation or nothing. The
//! Library's presentation anchor remains independent of the import receipt.
mod input;
mod plan;
mod publish;

use axum::Json;
use axum::extract::multipart::MultipartRejection;
use axum::extract::{Multipart, State};
use axum::http::{HeaderMap, StatusCode};
use serde::{Deserialize, Serialize};
use sqlx::PgTransaction;
use tokio::time::timeout;
use uuid::Uuid;

use super::original::StagedFile;
use super::presentation::Embedded;
use super::{
    ApiError, Lease, Library, Limits, Profile, STORAGE_TIMEOUT, intake, settings, store, upload,
    with_codec, working,
};
use plan::{Destination, Plan};

#[derive(Serialize)]
pub(super) struct Receipt {
    pub project_id: Uuid,
    pub entries: sqlx::types::Json<Vec<SavedEntry>>,
}

#[derive(Deserialize, Serialize)]
pub(super) struct SavedEntry {
    id: Uuid,
    file_id: Uuid,
    revision_id: Uuid,
    #[serde(skip_serializing_if = "Option::is_none")]
    member: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    bundle_sha256: Option<String>,
}

fn conflict() -> ApiError {
    ApiError(
        StatusCode::CONFLICT,
        "The selection or destination changed. Review it again.",
    )
}

struct Request {
    profile: Uuid,
    plan: Plan,
    intent: [u8; 32],
    bundle_sha256: Option<String>,
}

struct Staged {
    files: Vec<StagedFile>,
    embedded: Option<Embedded>,
}

type Reply = Result<(StatusCode, Json<Receipt>), ApiError>;

pub(super) async fn import(
    State(state): State<Library>,
    profile: Profile,
    headers: HeaderMap,
    body: Result<Multipart, MultipartRejection>,
) -> Reply {
    intake::require_local(&headers, profile)?;
    let lease = state.begin_transfer()?;
    let limits = state.limits;
    let body =
        body.map_err(|_| ApiError(StatusCode::BAD_REQUEST, "Send a multipart selection."))?;
    let (plan, sources) = timeout(upload::UPLOAD_TIMEOUT, input::receive(body, limits))
        .await
        .map_err(|_| ApiError(StatusCode::REQUEST_TIMEOUT, "Upload timed out."))??;
    let (plan, input) = with_codec(lease.clone(), move || {
        let input = sources.identify(&plan)?;
        Ok((plan, input))
    })
    .await?;
    let request = Request {
        profile: profile.0,
        plan,
        intent: input.intent,
        bundle_sha256: input.bundle_sha256,
    };
    let mut tx = state.pool.begin().await?;
    if let Some(receipt) = request.preflight(&mut tx).await? {
        return Ok((StatusCode::OK, Json(receipt)));
    }
    let backend = settings::backend(&mut tx, &state, request.plan.location_id).await?;
    let (request, staged) = process(with_codec(lease.clone(), move || {
        let files = input.sources.stage(&request.plan.entries, limits)?;
        let embedded = request.plan.initial_file(&files).and_then(|file| {
            file.parts
                .as_ref()
                .map(|parts| Embedded::from_staged(parts, Some(file.original.size)))
        });
        Ok((request, Staged { files, embedded }))
    }))
    .await?;
    request.check_targets(&mut tx, &staged.files).await?;
    store_group(&staged.files, |file| file.store(&backend, limits, &lease)).await?;
    request.commit(&state, tx, lease, staged).await
}

async fn process<T>(job: impl Future<Output = Result<T, ApiError>>) -> Result<T, ApiError> {
    timeout(upload::UPLOAD_TIMEOUT, job).await.map_err(|_| {
        ApiError(
            StatusCode::SERVICE_UNAVAILABLE,
            "Processing the selected files timed out.",
        )
    })?
}

async fn store_group<'a, T, F>(files: &'a [T], store: impl Fn(&'a T) -> F) -> Result<(), ApiError>
where
    F: Future<Output = Result<(), ApiError>>,
{
    // Allow more work than one file, but cap the time a group can occupy
    // a transfer slot and a database connection, even for 32 slow files.
    let budget = STORAGE_TIMEOUT * files.len().min(4) as u32;
    timeout(budget, async {
        for file in files {
            timeout(STORAGE_TIMEOUT, store(file))
                .await
                .map_err(|_| ApiError::storage("store grouped file"))??;
        }
        Ok(())
    })
    .await
    .map_err(|_| ApiError::storage("store grouped files"))?
}

impl Request {
    async fn reserve(&self, tx: &mut PgTransaction<'_>) -> Result<(), ApiError> {
        self.check_destination(tx).await?;
        settings::reserve(tx, self.plan.location_id).await
    }

    async fn preflight(&self, tx: &mut PgTransaction<'_>) -> Result<Option<Receipt>, ApiError> {
        if let Some(receipt) = self.replay(tx).await? {
            return Ok(Some(receipt));
        }
        match self.reserve(tx).await {
            Ok(()) => Ok(None),
            // A concurrent commit can advance the generation or be moved off a
            // now-removed location. Its receipt still takes priority.
            Err(error) if error.0 == StatusCode::CONFLICT => {
                self.replay(tx).await?.map(Some).ok_or(error)
            }
            Err(error) => Err(error),
        }
    }

    async fn replay(&self, tx: &mut PgTransaction<'_>) -> Result<Option<Receipt>, ApiError> {
        let id = self.plan.import_id;
        let Some(record) = intake::lookup(tx, self.profile, id).await? else {
            return Ok(None);
        };
        if record.intent_sha256.as_deref() != Some(self.intent.as_slice()) {
            return Err(conflict());
        }
        Ok(Some(Receipt {
            project_id: record.project_id,
            entries: record.entries.ok_or_else(conflict)?,
        }))
    }

    async fn check_destination(&self, tx: &mut PgTransaction<'_>) -> Result<(), ApiError> {
        let Destination::Existing {
            project_id,
            location_revision,
            generation,
        } = self.plan.destination
        else {
            return Ok(());
        };
        let binding = store::writer_location(&mut **tx, self.profile, project_id, false).await?;
        // This route only supports the person's own private work. Project
        // membership is not a declaration of rights to share the selection.
        let current: bool = sqlx::query_scalar(
            "select working_generation=$2 and not exists (
                select from project_members where project_id=$1 and profile_id<>$3
             ) from projects where id=$1",
        )
        .bind(project_id)
        .bind(generation)
        .bind(self.profile)
        .fetch_one(&mut **tx)
        .await?;
        if !current || binding != (self.plan.location_id, location_revision) {
            return Err(conflict());
        }
        Ok(())
    }

    async fn commit(
        &self,
        state: &Library,
        mut tx: PgTransaction<'_>,
        lease: Lease,
        staged: Staged,
    ) -> Reply {
        // Match the revision-policy writer: lock project and membership
        // before workshop settings. Never hold these locks across storage.
        if let Destination::Existing { project_id, .. } = self.plan.destination {
            store::writer_location(&mut *tx, self.profile, project_id, true).await?;
        }
        settings::lock(&mut tx).await?;
        if let Some(receipt) = self.replay(&mut tx).await? {
            return Ok((StatusCode::OK, Json(receipt)));
        }
        self.check_destination(&mut tx).await?;
        let receipt = self.publish(&mut tx, staged).await?;
        working::commit(state, tx, receipt.project_id, Some(lease), None).await?;
        Ok((StatusCode::CREATED, Json(receipt)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    use tokio::time::{Instant, sleep};

    #[tokio::test(start_paused = true)]
    async fn processing_timeout_is_not_a_size_rejection() {
        let elapsed = process(std::future::pending::<Result<(), ApiError>>()).await;
        assert_eq!(elapsed.unwrap_err().0, StatusCode::SERVICE_UNAVAILABLE);
        let rejected = process(async { Err::<(), _>(ApiError::size_limit()) }).await;
        assert_eq!(rejected.unwrap_err().0, StatusCode::PAYLOAD_TOO_LARGE);
    }

    async fn store(seconds: &u64) -> Result<(), ApiError> {
        sleep(Duration::from_secs(*seconds)).await;
        Ok(())
    }

    #[tokio::test(start_paused = true)]
    async fn sequential_storage_allows_progress_but_bounds_stalls_and_total_duration() {
        assert!(store_group(&[110, 110], store).await.is_ok());
        let start = Instant::now();
        let stalled = store_group(&[200, 10], store).await;
        assert_eq!(stalled.unwrap_err().0, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(start.elapsed(), STORAGE_TIMEOUT);
        let start = Instant::now();
        let over_budget = store_group(&[110; 32], store).await;
        assert_eq!(over_budget.unwrap_err().0, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(start.elapsed(), STORAGE_TIMEOUT * 4);
    }
}
