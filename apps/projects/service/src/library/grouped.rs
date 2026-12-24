//! A single reviewed selection publishes one generation or nothing. The
//! Library's presentation anchor remains independent of the import receipt.
mod copy;
mod from_artifact;
mod from_revision;
mod input;
mod plan;
mod publish;

use axum::extract::multipart::MultipartRejection;
use axum::extract::{DefaultBodyLimit, Multipart, State};
use axum::http::{HeaderMap, StatusCode};
use axum::{Json, Router, routing::post};
use sea_query::{Expr, ExprTrait, JoinType, Query};
use serde::{Deserialize, Serialize};
use tokio::time::{Instant, timeout, timeout_at};
use uuid::Uuid;

use super::original::StagedFile;
use super::presentation::Embedded;
use super::{
    ApiError, Lease, Library, Limits, Profile, STORAGE_TIMEOUT, cleanup, intake, settings, store,
    upload, with_codec, working,
};
use crate::database::{Transaction, query_tx};
use plan::{Destination, Plan};

const PLAN_BYTES: usize = 64 * 1024;

pub(super) fn routes() -> Router<Library> {
    Router::new()
        .route(
            "/api/projects/library/from-revision",
            post(from_revision::start),
        )
        .route(
            "/api/projects/library/from-artifact",
            post(from_artifact::attach),
        )
        .layer(DefaultBodyLimit::max(PLAN_BYTES))
}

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
    model_id: Option<Uuid>,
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
    let body = body
        .map_err(|_rejection| ApiError(StatusCode::BAD_REQUEST, "Send a multipart selection."))?;
    let (plan, sources) = timeout(upload::UPLOAD_TIMEOUT, input::receive(body))
        .await
        .map_err(|_elapsed| ApiError(StatusCode::REQUEST_TIMEOUT, "Upload timed out."))??;
    let deadline = Instant::now() + upload::UPLOAD_TIMEOUT;
    let (plan, input) = process(
        deadline,
        with_codec(lease.clone(), move || {
            let input = sources.identify(&plan)?;
            Ok((plan, input))
        }),
    )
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
    let mut sources = input.sources;
    let (request, staged) = tx
        .during_io(process(deadline, async {
            sources
                .resolve_inboxes(&state, profile, &request.plan.entries)
                .await?;
            with_codec(lease.clone(), move || {
                let files = sources.stage(&request.plan.entries, limits)?;
                let embedded = request
                    .plan
                    .initial_file(&files)
                    .and_then(|file| file.embedded.clone());
                Ok((request, Staged { files, embedded }))
            })
            .await
        }))
        .await?;
    request.check_targets(&mut tx, &staged.files).await?;
    let leftovers = tx
        .during_io(async {
            let leftovers =
                cleanup::expect(&state.pool, request.plan.location_id, &staged.files).await?;
            store_group(
                &staged.files,
                |file| file.storage_deadline(&backend),
                |file| file.store(&backend, &lease),
            )
            .await?;
            Ok::<_, ApiError>(leftovers)
        })
        .await?;
    cleanup::stored(&mut tx, leftovers).await?;
    request.commit(&state, tx, lease, staged).await
}

async fn process<T>(
    deadline: Instant,
    job: impl Future<Output = Result<T, ApiError>>,
) -> Result<T, ApiError> {
    timeout_at(deadline, job).await.map_err(|_elapsed| {
        ApiError(
            StatusCode::SERVICE_UNAVAILABLE,
            "Processing the selected files timed out.",
        )
    })?
}

async fn store_group<'a, T, F>(
    files: &'a [T],
    deadline: impl Fn(&T) -> std::time::Duration,
    store: impl Fn(&'a T) -> F,
) -> Result<(), ApiError>
where
    F: Future<Output = Result<(), ApiError>>,
{
    // Allow more work than one file, but cap the time a group can occupy
    // a transfer slot and a database connection, even for 32 slow files.
    let mut budgets: Vec<_> = files.iter().map(&deadline).collect();
    budgets.sort_unstable_by(|left, right| right.cmp(left));
    let budget = budgets.into_iter().take(4).sum();
    timeout(budget, async {
        for file in files {
            timeout(deadline(file), store(file))
                .await
                .map_err(|_elapsed| ApiError::storage("store grouped file"))??;
        }
        Ok(())
    })
    .await
    .map_err(|_elapsed| ApiError::storage("store grouped files"))?
}

impl Request {
    async fn reserve(&self, tx: &mut Transaction<'_>) -> Result<(), ApiError> {
        self.check_destination(tx).await?;
        settings::reserve(tx, self.plan.location_id).await
    }

    async fn preflight(&self, tx: &mut Transaction<'_>) -> Result<Option<Receipt>, ApiError> {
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

    async fn replay(&self, tx: &mut Transaction<'_>) -> Result<Option<Receipt>, ApiError> {
        Receipt::replay(tx, self.profile, self.plan.import_id, &self.intent).await
    }

    async fn check_destination(&self, tx: &mut Transaction<'_>) -> Result<(), ApiError> {
        let Destination::Existing {
            project_id,
            location_revision,
            generation,
        } = self.plan.destination
        else {
            return Ok(());
        };
        let location =
            private_project(tx, self.profile, project_id, location_revision, generation).await?;
        if location != self.plan.location_id {
            return Err(conflict());
        }
        Ok(())
    }

    async fn commit(
        &self,
        state: &Library,
        mut tx: Transaction<'_>,
        lease: Lease,
        staged: Staged,
    ) -> Reply {
        // Match the revision-policy writer: lock project and membership
        // before workshop settings. Never hold these locks across storage.
        if let Destination::Existing { project_id, .. } = self.plan.destination {
            store::writer_location(&mut tx, self.profile, project_id, true).await?;
        }
        settings::lock(&mut tx).await?;
        if let Some(receipt) = self.replay(&mut tx).await? {
            return Ok((StatusCode::OK, Json(receipt)));
        }
        self.check_destination(&mut tx).await?;
        let receipt = self.publish(&mut tx, staged).await?;
        settings::confirm_managed(state, self.plan.location_id).await?;
        working::commit(state, tx, receipt.project_id, Some(lease), None).await?;
        Ok((StatusCode::CREATED, Json(receipt)))
    }
}

// Membership is not a declaration of rights to share the selection.
async fn private_project(
    tx: &mut Transaction<'_>,
    profile: Uuid,
    project: Uuid,
    binding: Uuid,
    generation: i64,
) -> Result<Uuid, ApiError> {
    let other_members = Query::select()
        .expr(1_i32)
        .from("project_members")
        .and_where(Expr::col("project_id").eq(project))
        .and_where(Expr::col("profile_id").ne(profile))
        .take();
    let query = Query::select()
        .column(("p", "location_id"))
        .expr(
            Expr::col(("p", "location_revision"))
                .eq(binding)
                .and(Expr::col(("p", "working_generation")).eq(generation))
                .and(Expr::not_exists(other_members)),
        )
        .from_as("projects", "p")
        .join_as(
            JoinType::InnerJoin,
            "project_members",
            "m",
            Expr::col(("m", "project_id")).equals(("p", "id")),
        )
        .and_where(Expr::col(("p", "id")).eq(project))
        .and_where(Expr::col(("m", "profile_id")).eq(profile))
        .and_where(Expr::col(("m", "access")).eq("write"))
        .take();
    let (location, current): (Uuid, bool) =
        query_tx!(tx, query, query_as_with, fetch_optional)?.ok_or_else(ApiError::not_found)?;
    if !current {
        return Err(conflict());
    }
    Ok(location)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    use tokio::time::sleep;

    #[tokio::test(start_paused = true)]
    async fn fingerprinting_and_staging_share_one_processing_window() {
        let start = Instant::now();
        let deadline = start + upload::UPLOAD_TIMEOUT;
        assert!(process(deadline, store(&90)).await.is_ok());
        let staged = process(deadline, store(&40)).await;
        assert_eq!(staged.unwrap_err().0, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(start.elapsed(), upload::UPLOAD_TIMEOUT);
    }

    #[tokio::test(start_paused = true)]
    async fn processing_timeout_is_not_a_size_rejection() {
        let deadline = Instant::now() + upload::UPLOAD_TIMEOUT;
        let elapsed = process(deadline, std::future::pending::<Result<(), ApiError>>()).await;
        assert_eq!(elapsed.unwrap_err().0, StatusCode::SERVICE_UNAVAILABLE);
        let rejected = process(Instant::now() + upload::UPLOAD_TIMEOUT, async {
            Err::<(), _>(ApiError::size_limit())
        })
        .await;
        assert_eq!(rejected.unwrap_err().0, StatusCode::PAYLOAD_TOO_LARGE);
    }

    async fn store(seconds: &u64) -> Result<(), ApiError> {
        sleep(Duration::from_secs(*seconds)).await;
        Ok(())
    }

    #[tokio::test(start_paused = true)]
    async fn sequential_storage_allows_progress_but_bounds_stalls_and_total_duration() {
        let budget = |_: &u64| STORAGE_TIMEOUT;
        assert!(store_group(&[110, 110], budget, store).await.is_ok());
        let start = Instant::now();
        let stalled = store_group(&[200, 10], budget, store).await;
        assert_eq!(stalled.unwrap_err().0, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(start.elapsed(), STORAGE_TIMEOUT);
        let start = Instant::now();
        let over_budget = store_group(&[110; 32], budget, store).await;
        assert_eq!(over_budget.unwrap_err().0, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(start.elapsed(), STORAGE_TIMEOUT * 4);
    }
}
