//! A reviewed, single-entry import with a server-side original. The origin
//! identifies the source, but is neither an edit parent nor an input edge.
mod publish;

use axum::Json;
use axum::extract::{State, rejection::JsonRejection};
use axum::http::{HeaderMap, StatusCode};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::PgTransaction;
use uuid::Uuid;

use super::{ApiError, Lease, Library, Profile, Receipt, Reply, STORAGE_TIMEOUT, StagedFile};
use super::{conflict, intake, plan, private_project, settings, store, with_codec, working};
use crate::library::{models, original};

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Source {
    project_id: Uuid,
    revision_id: Uuid,
    location_revision: Uuid,
    generation: i64,
}

#[derive(Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
enum Destination {
    New {
        title: String,
    },
    NewModel {
        project_id: Uuid,
        location_revision: Uuid,
        generation: i64,
        name: String,
    },
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Selection {
    import_id: Uuid,
    source: Source,
    location_id: Uuid,
    destination: Destination,
    #[serde(skip_serializing_if = "Option::is_none")]
    permission: Option<plan::LegacyPermission>,
}

struct Request {
    selection: Selection,
    profile: Uuid,
    intent: [u8; 32],
}

impl Request {
    fn new(mut selection: Selection, profile: Uuid) -> Result<Self, ApiError> {
        match &mut selection.destination {
            Destination::New { title } => *title = plan::valid_title(title)?,
            Destination::NewModel { name, .. } => *name = models::valid_name(name)?,
        }
        let bytes = serde_json::to_vec(&("from-revision:v1", &selection))
            .map_err(ApiError::internal_cause("encode revision start"))?;
        Ok(Self {
            selection,
            profile,
            intent: Sha256::digest(bytes).into(),
        })
    }

    async fn replay(&self, tx: &mut PgTransaction<'_>) -> Result<Option<Receipt>, ApiError> {
        Receipt::replay(tx, self.profile, self.selection.import_id, &self.intent).await
    }

    async fn check(&self, tx: &mut PgTransaction<'_>) -> Result<Uuid, ApiError> {
        let source = &self.selection.source;
        let location = private_project(
            tx,
            self.profile,
            source.project_id,
            source.location_revision,
            source.generation,
        )
        .await?;
        if let Destination::NewModel {
            project_id,
            location_revision,
            generation,
            ..
        } = self.selection.destination
        {
            let destination =
                private_project(tx, self.profile, project_id, location_revision, generation)
                    .await?;
            if destination != self.selection.location_id {
                return Err(conflict());
            }
        }
        Ok(location)
    }

    async fn lock_projects(&self, tx: &mut PgTransaction<'_>) -> Result<(), ApiError> {
        // Opposite-direction copies acquire the same locks in the same order.
        let mut projects = vec![self.selection.source.project_id];
        if let Destination::NewModel { project_id, .. } = self.selection.destination {
            projects.push(project_id);
        }
        projects.sort_unstable();
        projects.dedup();
        for project in projects {
            store::writer_location(&mut **tx, self.profile, project, true).await?;
        }
        Ok(())
    }

    async fn stage(
        &self,
        tx: &mut PgTransaction<'_>,
        state: &Library,
        lease: &Lease,
    ) -> Result<StagedFile, ApiError> {
        let source = &self.selection.source;
        let location = self.check(tx).await?;
        let revision = store::revision(
            &mut **tx,
            self.profile,
            source.project_id,
            source.revision_id,
        )
        .await?
        .ok_or_else(ApiError::not_found)?;
        if revision.location_id != location {
            return Err(conflict());
        }
        self.credit(tx).await?;
        let staged = stage_original(tx, state, lease, revision, self.selection.location_id).await?;
        self.check(tx).await?;
        let destination = settings::backend(tx, state, self.selection.location_id).await?;
        staged.store(&destination, lease).await?;
        Ok(staged)
    }
}

/// Both server-side imports copy verified originals, never reconstructed ZIPs.
pub(super) async fn stage_original(
    tx: &mut PgTransaction<'_>,
    state: &Library,
    lease: &Lease,
    source: store::Revision,
    destination: Uuid,
) -> Result<StagedFile, ApiError> {
    let original = source
        .original
        .ok_or_else(|| {
            ApiError::invalid(
                "This revision has no retained original. A rebuilt package cannot replace it.",
            )
        })?
        .0;
    store::verify_manifest(
        source.manifest.as_deref(),
        source.manifest_sha256.as_deref(),
    )?;
    settings::reserve(tx, source.location_id).await?;
    settings::reserve(tx, destination).await?;
    let backend = settings::backend(tx, state, source.location_id).await?;
    let limits = state.limits;
    let (file, _) = original::download(original, &backend, lease).await?;
    let staged = with_codec(lease.clone(), move || {
        StagedFile::stage(file, source.file_name, limits)
    })
    .await?;
    store::verify_manifest(
        staged.parts.as_ref().map(|p| p.manifest()),
        source.manifest_sha256.as_deref(),
    )?;
    Ok(staged)
}

pub(super) async fn start(
    State(state): State<Library>,
    profile: Profile,
    headers: HeaderMap,
    body: Result<Json<Selection>, JsonRejection>,
) -> Reply {
    intake::require_local(&headers, profile)?;
    let Json(selection) =
        body.map_err(|_rejection| ApiError::invalid("Check the source and destination."))?;
    let request = Request::new(selection, profile.0)?;
    let mut tx = state.pool.begin().await?;
    if let Some(saved) = request.replay(&mut tx).await? {
        return Ok((StatusCode::OK, Json(saved)));
    }
    let lease = state.begin_transfer()?;
    let result = tokio::time::timeout(STORAGE_TIMEOUT, request.stage(&mut tx, &state, &lease))
        .await
        .map_err(ApiError::storage_cause("time out copying revision"))?;
    // A concurrent retry may have advanced the reviewed generation.
    if result.is_ok() {
        request.lock_projects(&mut tx).await?;
        settings::lock(&mut tx).await?;
    }
    if let Some(saved) = request.replay(&mut tx).await? {
        return Ok((StatusCode::OK, Json(saved)));
    }
    let staged = result?;
    request.check(&mut tx).await?;
    let location = request.selection.location_id;
    let receipt = request.publish(&mut tx, &staged).await?;
    settings::confirm_managed(&state, location).await?;
    let incoming = (receipt.entries[0].revision_id, staged.content);
    working::commit(&state, tx, receipt.project_id, Some(lease), Some(incoming)).await?;
    Ok((StatusCode::CREATED, Json(receipt)))
}
