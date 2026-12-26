mod records;
#[cfg(any(target_os = "linux", target_os = "macos"))]
mod selection;
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(super) mod tiering;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

use axum::Json;
use axum::extract::rejection::{JsonRejection, PathRejection};
use axum::extract::{Path, State};
use axum::http::StatusCode;
use futures_util::TryStreamExt;
use prism3d_contracts::storage::objects_v1::Content;
use serde::Deserialize;
use tempfile::TempDir;
use uuid::Uuid;

use super::storage::{self, Backend};
use super::{
    ApiError, Lease, Library, STORAGE_TIMEOUT, cleanup, managed, presentation, settings, store,
    transfer, with_codec,
};
use crate::Profile;
use crate::database::{Engine, Transaction};
use crate::three_mf::{self, BlobKey, Limits, Manifest};

// Bound the life of the request and its location reservations even when a
// long history keeps making progress. A full-size object can take hours.
const MAX_MANAGED_MOVE: Duration = Duration::from_hours(24);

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
        transfer::within(
            move_window(state.managed_storage.is_some()),
            "time out moving project",
            request.transfer(&mut tx, &state, profile.0, id, lease.clone()),
        )
        .await?;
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

fn move_window(managed: bool) -> Duration {
    if managed {
        MAX_MANAGED_MOVE
    } else {
        STORAGE_TIMEOUT
    }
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
        tx: &mut Transaction<'_>,
        state: &Library,
        profile: Uuid,
        id: Uuid,
        lease: Lease,
    ) -> Result<(), ApiError> {
        let history = records::History {
            project: id,
            approved: None,
        };
        let Some(prepared) = self.copy(tx, state, profile, history, lease).await? else {
            return Ok(());
        };
        transfer::within(STORAGE_TIMEOUT, "switch project location", async {
            let (current, revision) = store::writer_location(&mut *tx, profile, id, true).await?;
            if self.needed(current, revision)? {
                self.switch(tx, id, prepared).await?;
            }
            Ok(())
        })
        .await
    }

    async fn copy(
        &self,
        tx: &mut Transaction<'_>,
        state: &Library,
        profile: Uuid,
        history: records::History<'_>,
        lease: Lease,
    ) -> Result<Option<(Backend, Backend, Copied)>, ApiError> {
        let backends = transfer::within(
            STORAGE_TIMEOUT,
            "reserve move locations",
            self.prepare(tx, state, profile, history.project),
        )
        .await?;
        let Some((source, destination)) = backends else {
            return Ok(None);
        };
        let copy = async |view: &mut Transaction<'_>| {
            copy_history(view, history, &source, &destination, state.limits, &lease).await
        };
        let copied = if tx.engine() == Engine::Sqlite {
            // Allow journal writes through the pool while streaming from
            // a read snapshot. Keep the large S3 future off the stack.
            tx.during_io(Box::pin(async {
                let mut read = state.pool.read().await?;
                copy(&mut read).await
            }))
            .await?
        } else {
            Box::pin(copy(tx)).await?
        };
        Ok(Some((source, destination, copied)))
    }

    // Both paths lock the writer and compare their original binding first.
    async fn switch(
        &self,
        tx: &mut Transaction<'_>,
        id: Uuid,
        (source, destination, copied): (Backend, Backend, Copied),
    ) -> Result<(), ApiError> {
        records::switch(tx, id, self.location_id, &copied.revisions).await?;
        if matches!(source, Backend::Managed(_)) {
            cleanup::moved(tx, self.source_id, &copied.contents).await?;
        }
        source.confirm_binding().await?;
        destination.confirm_binding().await
    }

    async fn prepare(
        &self,
        tx: &mut Transaction<'_>,
        state: &Library,
        profile: Uuid,
        id: Uuid,
    ) -> Result<Option<(Backend, Backend)>, ApiError> {
        let mut locations = [self.source_id, self.location_id];
        locations.sort_unstable();
        for location in locations {
            settings::reserve(tx, location).await?;
        }
        // Location reservations protect both backends through commit. Project
        // writers need not wait for storage I/O: lock and compare only at the end.
        let (current, revision) = store::writer_location(&mut *tx, profile, id, false).await?;
        if !self.needed(current, revision)? {
            return Ok(None);
        }
        let source = settings::backend(tx, state, self.source_id).await?;
        let destination = settings::backend(tx, state, self.location_id).await?;
        Ok(Some((source, destination)))
    }
}

#[derive(Default)]
struct Copied {
    revisions: Vec<records::Key>,
    contents: BTreeSet<BlobKey>,
}

async fn copy_history(
    tx: &mut Transaction<'_>,
    history: records::History<'_>,
    source: &Backend,
    destination: &Backend,
    limits: Limits,
    lease: &Lease,
) -> Result<Copied, ApiError> {
    let mut revisions = records::revisions(tx, history.project, false);
    let mut copied = Copied::default();
    let managed = matches!(
        (source, destination),
        (Backend::Managed(_), Backend::Managed(_))
    );
    while let Some(revision) = transfer::within(STORAGE_TIMEOUT, "read move revision", async {
        Ok(revisions.try_next().await?)
    })
    .await?
    {
        let (key, manifest) = revision.checked()?;
        history.check(copied.revisions.len(), &key)?;
        if let Some(manifest) = manifest {
            transfer::package_bytes(Some(&manifest), limits)?;
            copied
                .contents
                .extend(manifest.parts().iter().map(|part| part.digest()));
            copy_parts(source, destination, manifest, limits, lease).await?;
        }
        if let Some(original) = &key.original {
            transfer::check_original_size(original.size)?;
            let copy = original.copy_to(source, destination, lease);
            if managed {
                copy_managed_object(original.size, copy).await?;
            } else {
                copy.await?;
            }
            copied.contents.insert(original.sha256);
        }
        copied.revisions.push(key);
    }
    if copied.revisions.is_empty() {
        return Err(changed());
    }
    Ok(copied)
}

async fn copy_managed_object(
    bytes: u64,
    copy: impl Future<Output = Result<(), ApiError>>,
) -> Result<(), ApiError> {
    // Each object in the streamed history gets its own window: a remote
    // source read, streaming into destination scratch, PUT, verify and
    // publication readback. The hard move window still caps their total.
    transfer::within(
        managed::transfer_timeout(bytes) * 5,
        "copy managed project object",
        copy,
    )
    .await
}

async fn copy_parts(
    source: &Backend,
    destination: &Backend,
    manifest: Manifest,
    limits: Limits,
    lease: &Lease,
) -> Result<(), ApiError> {
    if let (Backend::Managed(from), Backend::Managed(to)) = (source, destination) {
        let contents: BTreeMap<_, _> = manifest
            .parts()
            .iter()
            .map(|part| (part.digest(), part.size()))
            .collect();
        for (key, bytes) in contents {
            copy_managed_object(
                bytes,
                from.copy_to(
                    to,
                    Content {
                        bytes,
                        sha256: key.bytes(),
                    },
                    key,
                ),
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

#[cfg(test)]
mod tests {
    use std::future::pending;

    use tokio::time::{Instant, sleep};

    use super::*;
    use crate::library::api_error::STORAGE_UNAVAILABLE;

    // Model remote and local passes at 1 MiB/s without allocating their bytes.
    const LARGE_ORIGINAL: u64 = 5 * 1024 * 1024 * 1024;

    async fn five_pass_copy(seconds_per_pass: u64) -> Result<(), ApiError> {
        for _ in 0..5 {
            sleep(Duration::from_secs(seconds_per_pass)).await;
        }
        Ok(())
    }

    async fn copy_large_history(revisions: usize) -> Result<(), ApiError> {
        for _ in 0..revisions {
            copy_managed_object(LARGE_ORIGINAL, five_pass_copy(5_120)).await?;
        }
        Ok(())
    }

    #[tokio::test(start_paused = true)]
    async fn multiple_large_revisions_get_time_for_all_copy_and_verification_passes() {
        let start = Instant::now();
        assert_eq!(
            transfer::within(move_window(true), "move", copy_large_history(2)).await,
            Ok(())
        );
        assert_eq!(start.elapsed(), Duration::from_secs(51_200));
    }

    #[tokio::test(start_paused = true)]
    async fn a_stalled_small_object_does_not_hold_the_entire_move_window() {
        let start = Instant::now();
        let copy = copy_managed_object(8192, pending::<Result<(), ApiError>>());
        assert_eq!(
            transfer::within(move_window(true), "move", copy).await,
            Err(STORAGE_UNAVAILABLE)
        );
        assert_eq!(start.elapsed(), Duration::from_secs(905));
    }

    #[tokio::test(start_paused = true)]
    async fn a_progressing_history_still_cannot_hold_locations_indefinitely() {
        let start = Instant::now();
        assert_eq!(
            transfer::within(move_window(true), "move", copy_large_history(4)).await,
            Err(STORAGE_UNAVAILABLE)
        );
        assert_eq!(start.elapsed(), Duration::from_hours(24));
    }

    #[tokio::test(start_paused = true)]
    async fn legacy_move_has_one_window_for_the_whole_history() {
        let start = Instant::now();
        let history = async {
            sleep(Duration::from_secs(100)).await;
            sleep(Duration::from_secs(100)).await;
            Ok(())
        };
        assert_eq!(
            transfer::within(move_window(false), "move", history).await,
            Err(STORAGE_UNAVAILABLE)
        );
        assert_eq!(start.elapsed(), Duration::from_secs(180));
    }
}
