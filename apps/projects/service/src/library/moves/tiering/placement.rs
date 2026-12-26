//! Private Library boundary. The browser can propose one saved rule, never
//! a destination, a list of inputs, an approving identity or a worker run.
mod review;
mod status;

use axum::extract::{
    DefaultBodyLimit, Path, State,
    rejection::{JsonRejection, PathRejection},
};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use prism3d_contracts::storage::objects_v1::StorageError;
use prism3d_storage::registry::{PolicyAssignment, PolicySubject, PolicyVersion, SavedPolicy};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::{
    ApiError, Approval, Library, ProjectTiering, Writer, database, journal, metadata, refusal,
    store,
};
use crate::Profile;

pub(in crate::library) fn routes() -> Router<Library> {
    Router::new()
        .route(
            "/api/projects/library/{id}/placement",
            get(read).post(decide),
        )
        .layer(DefaultBodyLimit::max(4096))
}

type Id = Result<Path<Uuid>, PathRejection>;

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
enum Decision {
    Preview { choice: Choice },
    Approve { choice: Choice, review: String },
    Withdraw { operation: Uuid },
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Choice {
    location_revision: Uuid,
    previous: Option<Uuid>,
    policy_id: Uuid,
    policy_revision: Uuid,
}

struct Placement {
    tiers: ProjectTiering,
    writer: Writer,
    source: Uuid,
    revision: Uuid,
    assignment: Option<PolicyAssignment>,
    receipt: Option<Approval>,
}

impl Placement {
    async fn load(state: Library, writer: Writer) -> Result<Self, StorageError> {
        let Writer { profile, project } = writer;
        let mut tx = state.pool.read().await.map_err(database)?;
        let (source, revision) = store::writer_location(&mut tx, profile, project, false)
            .await
            .map_err(refusal)?;
        let receipt = journal::load(&mut tx, project).await?;
        drop(tx);
        let tiers = ProjectTiering::new(state).ok_or(StorageError::Unavailable)?;
        let assignment = tiers
            .port
            .policy_assignment(&tiers.storage.grant, PolicySubject(project))
            .await?;
        Ok(Self {
            tiers,
            writer,
            source,
            revision,
            assignment,
            receipt,
        })
    }

    async fn policies(&self) -> Result<Vec<SavedPolicy>, StorageError> {
        self.tiers
            .port
            .policy_choices(&self.tiers.storage.grant, self.source.into())
            .await
    }

    // Do not disclose a slow preview or status after a writer lost access.
    async fn confirm(&self) -> Result<(), StorageError> {
        let Writer { profile, project } = self.writer;
        let current = store::writer_location(&self.tiers.state.pool, profile, project, false)
            .await
            .map_err(refusal)?;
        if current != (self.source, self.revision)
            || self
                .tiers
                .port
                .policy_assignment(&self.tiers.storage.grant, PolicySubject(project))
                .await?
                != self.assignment
        {
            return Err(StorageError::Conflict);
        }
        Ok(())
    }

    async fn decide(self, action: Decision) -> Result<Response, StorageError> {
        match action {
            Decision::Preview { choice } => {
                let assessment = self.assess(&choice).await?;
                self.confirm().await?;
                return Ok(Json(assessment).into_response());
            }
            Decision::Approve { choice, review } => {
                let assessment = self.assess(&choice).await?;
                if assessment.review.as_ref() != Some(&review) {
                    return Err(StorageError::Conflict);
                }
                self.tiers
                    .commit_approval(
                        self.writer,
                        self.revision,
                        self.assignment,
                        assessment.policy,
                        Some(assessment.fingerprint),
                    )
                    .await?;
            }
            Decision::Withdraw { operation } => {
                // Only fall back to the journal after confirmed absence in
                // Storage. withdraw rechecks this under the project lock.
                let observed = self
                    .assignment
                    .or_else(|| self.receipt.as_ref().map(Approval::assignment))
                    .filter(|a| a.revision == operation)
                    .ok_or(StorageError::Conflict)?;
                self.tiers.withdraw(self.writer.profile, observed).await?;
            }
        }
        Ok(StatusCode::NO_CONTENT.into_response())
    }
}

fn writer(profile: Profile, path: Id) -> Result<Writer, Error> {
    let Path(project) = path.map_err(|_rejection| Error(ApiError::not_found()))?;
    Ok(Writer {
        profile: profile.0,
        project,
    })
}

async fn read(
    State(state): State<Library>,
    profile: Profile,
    path: Id,
) -> Result<Json<status::Status>, Error> {
    let writer = writer(profile, path)?;
    Ok(Json(
        metadata(async {
            let placement = Placement::load(state, writer).await?;
            let status = placement.status().await?;
            placement.confirm().await?;
            Ok(status)
        })
        .await?,
    ))
}

async fn decide(
    State(state): State<Library>,
    profile: Profile,
    path: Id,
    body: Result<Json<Decision>, JsonRejection>,
) -> Result<Response, Error> {
    let writer = writer(profile, path)?;
    let Json(action) =
        body.map_err(|error| Error(ApiError(error.status(), "Send a placement decision.")))?;
    Ok(metadata(async { Placement::load(state, writer).await?.decide(action).await }).await?)
}

struct Error(ApiError);

impl From<StorageError> for Error {
    fn from(reason: StorageError) -> Self {
        Self(match reason {
            StorageError::Missing | StorageError::Forbidden => ApiError::not_found(),
            StorageError::Conflict => {
                ApiError(StatusCode::CONFLICT, "Review the current placement.")
            }
            StorageError::Unavailable
            | StorageError::WrongRoot
            | StorageError::Uncertain
            | StorageError::Unverified
            | StorageError::InvalidRange
            | StorageError::Capacity => ApiError::storage_cause("check project placement")(reason),
        })
    }
}

impl IntoResponse for Error {
    fn into_response(self) -> Response {
        let ApiError(status, error) = self.0;
        let code = match status {
            StatusCode::NOT_FOUND => "project_not_found",
            StatusCode::CONFLICT => "placement_changed",
            StatusCode::SERVICE_UNAVAILABLE => "placement_unavailable",
            _ => "invalid_placement",
        };
        (
            status,
            Json(serde_json::json!({ "code": code, "error": error })),
        )
            .into_response()
    }
}
