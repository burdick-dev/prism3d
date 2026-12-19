mod records;

use std::sync::Arc;

use axum::Json;
use axum::extract::rejection::{JsonRejection, PathRejection};
use axum::extract::{Path, State};
use axum::http::StatusCode;
use futures_util::TryStreamExt;
use serde::Deserialize;
use sqlx::PgTransaction;
use tempfile::TempDir;
use uuid::Uuid;

use super::storage::{self, Backend};
use super::{ApiError, Lease, Library, STORAGE_TIMEOUT, presentation, settings, store, with_codec};
use crate::Profile;
use crate::three_mf::{self, Limits, Manifest};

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
    let Path(id) = path.map_err(|_| ApiError::not_found())?;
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
            .map_err(|_| ApiError::storage("time out moving project"))??;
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
        super::rights::reserve_copy(tx, id).await?;
        let source = settings::backend(tx, state, self.source_id).await?;
        let destination = settings::backend(tx, state, self.location_id).await?;
        let copied = copy_history(tx, id, &source, &destination, state.limits, &lease).await?;
        let (current, revision) = store::writer_location(&mut **tx, profile, id, true).await?;
        if self.needed(current, revision)? {
            records::switch(tx, id, self.location_id, &copied).await?;
        }
        Ok(())
    }
}

async fn copy_history(
    tx: &mut PgTransaction<'_>,
    id: Uuid,
    source: &Backend,
    destination: &Backend,
    limits: Limits,
    lease: &Lease,
) -> Result<Vec<records::Key>, ApiError> {
    let mut revisions = records::revisions(tx, id, false);
    let mut copied = Vec::new();
    while let Some(revision) = revisions.try_next().await? {
        copied.push(copy_revision(source, destination, revision, limits, lease).await?);
    }
    if copied.is_empty() {
        return Err(changed());
    }
    Ok(copied)
}

async fn copy_revision(
    source: &Backend,
    destination: &Backend,
    revision: records::Revision,
    limits: Limits,
    lease: &Lease,
) -> Result<records::Key, ApiError> {
    let (key, manifest) = revision.checked()?;
    if let Some(manifest) = manifest {
        copy_parts(source, destination, manifest, limits, lease).await?;
    }
    if let Some(original) = &key.original {
        original.copy_to(source, destination, limits, lease).await?;
    }
    Ok(key)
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
        let output = tempfile::tempfile().map_err(|_| ApiError::local("create move spool"))?;
        three_mf::rebuild(&manifest, output, |key| {
            storage::open_fetched(&directory, key)
        })
        .map_err(|_| ApiError::storage("verify moved package"))?;
        Ok(directory)
    })
    .await
}
