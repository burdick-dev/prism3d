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
    settings::reserve(&mut tx, request.plan.location_id).await?;
    let backend = settings::backend(&mut tx, &state, request.plan.location_id).await?;
    let (request, staged) = timeout(
        upload::UPLOAD_TIMEOUT,
        with_codec(lease.clone(), move || {
            let files = input.sources.stage(&request.plan.entries, limits)?;
            let embedded = request.plan.initial_file(&files).and_then(|file| {
                file.parts
                    .as_ref()
                    .map(|parts| Embedded::from_staged(parts, Some(file.original.size)))
            });
            Ok((request, Staged { files, embedded }))
        }),
    )
    .await
    .map_err(|_| ApiError::size_limit())??;
    request.check_targets(&mut tx, &staged.files).await?;
    timeout(STORAGE_TIMEOUT, async {
        for file in &staged.files {
            file.store(&backend, limits, &lease).await?;
        }
        Ok::<_, ApiError>(())
    })
    .await
    .map_err(|_| ApiError::storage("store grouped files"))??;
    request.commit(&state, tx, lease, staged).await
}

impl Request {
    async fn preflight(&self, tx: &mut PgTransaction<'_>) -> Result<Option<Receipt>, ApiError> {
        if let Some(receipt) = self.replay(tx).await? {
            return Ok(Some(receipt));
        }
        match self.check_destination(tx, false).await {
            Ok(()) => Ok(None),
            // A concurrent commit between lookup and the generation check can
            // make this very request stale. Its receipt still takes priority.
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

    async fn check_destination(
        &self,
        tx: &mut PgTransaction<'_>,
        lock: bool,
    ) -> Result<(), ApiError> {
        let Destination::Existing {
            project_id,
            location_revision,
            generation,
        } = self.plan.destination
        else {
            return Ok(());
        };
        let binding = store::writer_location(&mut **tx, self.profile, project_id, lock).await?;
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
        // Serialize across both single-file and grouped import IDs only after
        // all I/O. A matching concurrent commit wins over a stale generation.
        settings::lock(&mut tx).await?;
        if let Some(receipt) = self.replay(&mut tx).await? {
            return Ok((StatusCode::OK, Json(receipt)));
        }
        self.check_destination(&mut tx, true).await?;
        let receipt = self.publish(&mut tx, staged).await?;
        working::commit(state, tx, receipt.project_id, Some(lease), None).await?;
        Ok((StatusCode::CREATED, Json(receipt)))
    }
}
