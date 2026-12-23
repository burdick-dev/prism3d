mod records;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use axum::Json;
use axum::extract::rejection::{JsonRejection, PathRejection};
use axum::extract::{Path, State};
use axum::http::StatusCode;
use futures_util::TryStreamExt;
use prism3d_contracts::storage::objects_v1::Content;
use serde::Deserialize;
use sqlx::PgTransaction;
use tempfile::TempDir;
use uuid::Uuid;

use super::storage::{self, Backend};
use super::{
    ApiError, Lease, Library, STORAGE_TIMEOUT, cleanup, presentation, settings, store, with_codec,
};
use crate::Profile;
use crate::three_mf::{self, BlobKey, Limits, Manifest};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Move {
    source_id: Uuid,
    location_revision: Uuid,
    location_id: Uuid,
}

pub(super) async fn move_project(
    State(state): State<Library>,
    profile: Profile,
    path: Result<Path<Uuid>, PathRejection>,
    body: Result<Json<Move>, JsonRejection>,
) -> Result<Json<store::Project>, ApiError> {
    let Path(id) = path.map_err(|_rejection| ApiError::not_found())?;
    let Json(request) =
        body.map_err(|error| ApiError(error.status(), "Send valid project move JSON."))?;
    let mut project = store::get(&state.pool, profile.0, id)
        .await?
        .filter(|project| project.can_move)
        .ok_or_else(ApiError::not_found)?;
    if request.needed(project.location_id, project.location_revision)? {
        let lease = state.begin_transfer()?;
        let mut tx = state.pool.begin().await?;
        let transfer = request.transfer(&mut tx, &state, profile.0, id, lease.clone());
        tokio::time::timeout(STORAGE_TIMEOUT, transfer)
            .await
            .map_err(|_elapsed| ApiError::storage("time out moving project"))??;
        super::working::commit(&state, tx, id, Some(lease), None).await?;
        project = store::get(&state.pool, profile.0, id)
            .await?
            .ok_or_else(ApiError::not_found)?;
    }
    Ok(Json(
        presentation::hydrate(&state, profile.0, project).await,
    ))
}

fn changed() -> ApiError {
    ApiError(
        StatusCode::CONFLICT,
        "The project changed. Reload it and try the move again.",
    )
}

impl Move {
    fn needed(&self, current: Uuid, revision: Uuid) -> Result<bool, ApiError> {
        if current == self.location_id {
            // The previous response may have been lost, even if the source
            // location has since been removed.
            Ok(false)
        } else if current == self.source_id && revision == self.location_revision {
            Ok(true)
        } else {
            Err(changed())
        }
    }

    async fn transfer(
        &self,
        tx: &mut PgTransaction<'_>,
        state: &Library,
        profile: Uuid,
        id: Uuid,
        lease: Lease,
    ) -> Result<(), ApiError> {
        let mut locations = [self.source_id, self.location_id];
        locations.sort_unstable();
        for location in locations {
            settings::reserve(tx, location).await?;
        }
        // Location reservations protect both backends through commit. Project
        // writers need not wait for storage I/O: lock and compare only at the end.
        let (current, revision) = store::writer_location(&mut **tx, profile, id, false).await?;
        if !self.needed(current, revision)? {
            return Ok(());
        }
        let source = settings::backend(tx, state, self.source_id).await?;
        let destination = settings::backend(tx, state, self.location_id).await?;
        let copied = copy_history(tx, id, &source, &destination, state.limits, &lease).await?;
        let (current, revision) = store::writer_location(&mut **tx, profile, id, true).await?;
        if self.needed(current, revision)? {
            records::switch(tx, id, self.location_id, &copied.revisions).await?;
            if state.managed_storage.is_some() {
                cleanup::moved(tx, self.source_id, &copied.contents).await?;
            }
            source.confirm_binding().await?;
            destination.confirm_binding().await?;
        }
        Ok(())
    }
}

#[derive(Default)]
struct Copied {
    revisions: Vec<records::Key>,
    contents: BTreeSet<BlobKey>,
}

async fn copy_history(
    tx: &mut PgTransaction<'_>,
    id: Uuid,
    source: &Backend,
    destination: &Backend,
    limits: Limits,
    lease: &Lease,
) -> Result<Copied, ApiError> {
    let mut revisions = records::revisions(tx, id, false);
    let mut copied = Copied::default();
    while let Some(revision) = revisions.try_next().await? {
        let (key, manifest) = revision.checked()?;
        if let Some(manifest) = manifest {
            copied.contents.extend(manifest.blob_keys());
            copy_parts(source, destination, manifest, limits, lease).await?;
        }
        if let Some(original) = &key.original {
            original.copy_to(source, destination, lease).await?;
            copied.contents.insert(original.sha256);
        }
        copied.revisions.push(key);
    }
    if copied.revisions.is_empty() {
        return Err(changed());
    }
    Ok(copied)
}

async fn copy_parts(
    source: &Backend,
    destination: &Backend,
    manifest: Manifest,
    limits: Limits,
    lease: &Lease,
) -> Result<(), ApiError> {
    let parts = manifest.parts();
    if parts.len() > limits.entries
        || parts
            .iter()
            .try_fold(limits.expanded_bytes, |left, part| {
                left.checked_sub(part.size())
            })
            .is_none()
    {
        return Err(ApiError::storage("check moved package limits"));
    }
    if let (Backend::Managed(from), Backend::Managed(to)) = (source, destination) {
        let contents: BTreeMap<_, _> = parts
            .iter()
            .map(|part| (part.digest(), part.size()))
            .collect();
        for (key, bytes) in contents {
            from.copy_to(
                to,
                Content {
                    bytes,
                    sha256: key.bytes(),
                },
                key,
            )
            .await?;
        }
        return Ok(());
    }
    let manifest = Arc::new(manifest);
    let directory = verified_parts(source, manifest.clone(), limits, lease).await?;
    destination.put_parts(&manifest, directory.path()).await?;
    drop(directory);
    // A conditional put can succeed by reusing existing bytes. Read them back
    // and check their uncompressed identity, not the gzip representation.
    verified_parts(destination, manifest, limits, lease).await?;
    Ok(())
}

async fn verified_parts(
    backend: &Backend,
    manifest: Arc<Manifest>,
    limits: Limits,
    lease: &Lease,
) -> Result<TempDir, ApiError> {
    let directory = backend.fetch(&manifest, limits).await?;
    with_codec(lease.clone(), move || {
        let output = tempfile::tempfile().map_err(ApiError::local_cause("create move spool"))?;
        three_mf::rebuild(&manifest, output, |key| {
            storage::open_fetched(&directory, key)
        })
        .map_err(ApiError::storage_cause("verify moved package"))?;
        Ok(directory)
    })
    .await
}
