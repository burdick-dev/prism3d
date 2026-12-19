//! A scan is read-only. An apply resamples the directory and accepts just
//! one exact observation; neither request accepts an arbitrary storage path.
mod capture;
mod compare;
#[cfg(test)]
mod tests;

use std::collections::HashMap;

use axum::Json;
use axum::extract::{Path, State, rejection::JsonRejection};
use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use sqlx::PgTransaction;
use tokio::time::timeout;
use uuid::Uuid;

use super::{ApiError, Library, ProjectPath, Publication, Working, manifest::Manifest};
use crate::Profile;
use crate::library::{
    STORAGE_TIMEOUT, files, files::Saved, original::StagedFile, policies, rights, settings,
    storage::Observed, store, with_codec,
};
use compare::{Change, Kind, Tracked};

#[derive(Serialize)]
pub(in crate::library) struct Scan {
    generation: i64,
    location_revision: Uuid,
    changes: Vec<Change>,
    capture: Option<capture::Plan>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::library) struct Apply {
    generation: i64,
    location_revision: Uuid,
    change: Change,
    model_id: Option<Uuid>,
    automatic: Option<String>,
}

#[derive(Deserialize)]
struct Model {
    path: String,
    id: Uuid,
}

#[derive(Deserialize)]
pub(super) struct Baseline {
    models: Vec<Model>,
    pub(super) files: Vec<super::PublishedFile>,
}

pub(super) fn baseline(document: &[u8]) -> Result<Baseline, ApiError> {
    serde_json::from_slice(document)
        .map_err(|_| ApiError::internal("read working directory receipt"))
}

pub(super) fn stale() -> ApiError {
    ApiError(
        StatusCode::CONFLICT,
        "The project or working files changed. Scan again before continuing.",
    )
}

fn unavailable() -> ApiError {
    ApiError::storage("time out scanning working directory")
}

pub(in crate::library) async fn scan(
    State(state): State<Library>,
    profile: Profile,
    path: ProjectPath,
    body: Result<Json<super::Prepare>, JsonRejection>,
) -> Result<Json<Scan>, ApiError> {
    let Path(id) = path.map_err(|_| ApiError::not_found())?;
    let Json(_) = body.map_err(|_| ApiError::invalid("Send an empty JSON object."))?;
    timeout(STORAGE_TIMEOUT, inspect(&state, profile.0, id, None))
        .await
        .map_err(|_| unavailable())?
        .map(|review| Json(review.scan))
}

pub(in crate::library) async fn apply(
    State(state): State<Library>,
    profile: Profile,
    path: ProjectPath,
    body: Result<Json<Apply>, JsonRejection>,
) -> Result<Json<Saved>, ApiError> {
    let Path(id) = path.map_err(|_| ApiError::not_found())?;
    let Json(request) = body.map_err(|_| ApiError::invalid("Choose a scanned change."))?;
    let review = timeout(
        STORAGE_TIMEOUT,
        inspect(&state, profile.0, id, Some(&request)),
    )
    .await
    .map_err(|_| unavailable())??;
    review.accept(&state, profile.0, request).await.map(Json)
}

struct Review {
    tx: PgTransaction<'static>,
    work: Working,
    scan: Scan,
    staged: Prepared,
    lease: super::Lease,
}

enum Prepared {
    Unchanged,
    Import(Box<StagedFile>),
    Restore(super::Backend, std::fs::File),
}

async fn inspect(
    state: &Library,
    profile: Uuid,
    project: Uuid,
    request: Option<&Apply>,
) -> Result<Review, ApiError> {
    let mut tx = state.pool.begin().await?;
    store::writer_location(&mut *tx, profile, project, false).await?;
    let work = Working::load(&mut tx, project).await?;
    if !work.ready {
        return Err(ApiError(
            StatusCode::CONFLICT,
            "Prepare the working directory before scanning.",
        ));
    }
    if request.is_some_and(|r| {
        r.generation != work.generation || r.location_revision != work.location_revision
    }) {
        return Err(stale());
    }
    let lease = match request {
        Some(_) => state.begin_transfer()?,
        None => state
            .scan_slots
            .clone()
            .try_acquire_owned()
            .map(std::sync::Arc::new)
            .map_err(|_| {
                ApiError(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "Working directory scans are busy. Try again shortly.",
                )
            })?,
    };
    settings::reserve(&mut tx, work.location_id).await?;
    let backend = settings::backend(&mut tx, state, work.location_id).await?;
    let mut publication = Publication {
        work: &work,
        backend: &backend,
        pool: &state.pool,
        limits: state.limits,
        lease: lease.clone(),
        incoming: None,
    };
    let document: Vec<u8> = sqlx::query_scalar(
        "select manifest from project_working_directories where project_id=$1 and generation=$2 and location_revision=$3",
    ).bind(project).bind(work.generation).bind(work.location_revision)
        .fetch_optional(&mut *tx).await?.ok_or_else(stale)?;
    let mut scan = inventory(&mut tx, &publication, &document).await?;
    let staged = if let Some(request) = request {
        let quiet = scan.validate(request)?;
        if matches!(request.change.kind, Kind::Modified | Kind::Conflict) {
            rights::check_remix(&mut tx, project, profile, request.change.revision_id, &[]).await?;
        }
        request
            .change
            .prepare(&mut tx, &mut publication, &document, quiet)
            .await?
    } else {
        if let Some(plan) = &mut scan.capture {
            plan.retain_remixable(&mut tx, project, profile).await?;
        }
        Prepared::Unchanged
    };
    store::writer_location(&mut *tx, profile, project, false).await?;
    work.check_current(&mut tx).await?;
    Ok(Review {
        tx,
        work,
        scan,
        staged,
        lease,
    })
}

async fn inventory(
    tx: &mut PgTransaction<'_>,
    publication: &Publication<'_>,
    document: &[u8],
) -> Result<Scan, ApiError> {
    let work = publication.work;
    // Only the database receipt determines which paths are current. On-disk
    // project.json is compared byte-for-byte, never parsed as instructions.
    let baseline = baseline(document)?;
    let mut current: HashMap<_, _> = baseline
        .files
        .into_iter()
        .map(|file| (file.path, file.revision_id))
        .collect();
    let mut tracked: Vec<Tracked> = sqlx::query_as(
        "select w.path, w.revision_id, w.size, w.sha256, r.file_id, r.revision_number, f.model_id,
                f.kind, floor(extract(epoch from now()-r.saved_at))::bigint as revision_age
         from project_working_paths w join project_file_revisions r on r.id=w.revision_id
         join project_files f on f.id=r.file_id and f.project_id=w.project_id
         where w.project_id=$1 and w.location_id=$2 and w.copied_to is not null",
    )
    .bind(work.id)
    .bind(work.location_id)
    .fetch_all(&mut **tx)
    .await?;
    for file in &mut tracked {
        if let Some(revision) = current.remove(&file.path) {
            if revision != file.revision_id {
                return Err(stale());
            }
            file.current = true;
        }
    }
    if !current.is_empty() {
        return Err(stale());
    }
    work.check_current(tx).await?;
    let observed = publication
        .backend
        .scan_working(&work.directory(), document)
        .await?;
    let rules = policies::Layers::project(tx, work.id).await?;
    Ok(Scan::plan(work, tracked, observed, &baseline.models, rules))
}

impl Change {
    async fn prepare(
        &self,
        tx: &mut PgTransaction<'_>,
        publication: &mut Publication<'_>,
        document: &[u8],
        quiet: u64,
    ) -> Result<Prepared, ApiError> {
        let hash = self.sha256.as_deref().ok_or_else(stale)?;
        if self.kind == Kind::Missing {
            let mut manifest = Manifest::load(tx, publication.work).await?;
            let file = manifest
                .stage_restore(publication, tx, self.revision_id.ok_or_else(stale)?, hash)
                .await?;
            return Ok(Prepared::Restore(publication.backend.clone(), file));
        }
        let name = files::file_name(self.path.rsplit('/').next().ok_or_else(stale)?)?;
        let input = publication
            .backend
            .snapshot_working(
                &publication.work.directory(),
                &self.path,
                hash,
                document,
                quiet,
            )
            .await?;
        if self.kind == Kind::Renamed {
            return Ok(Prepared::Unchanged);
        }
        let limits = publication.limits;
        let file = with_codec(publication.lease.clone(), move || {
            StagedFile::stage(input, name, limits)
        })
        .await?;
        if file.original.sha256.to_string() != hash || file.original.size != self.size {
            return Err(stale());
        }
        file.store(publication.backend, limits, &publication.lease)
            .await?;
        Ok(Prepared::Import(Box::new(file)))
    }
}

impl Review {
    async fn accept(
        mut self,
        state: &Library,
        profile: Uuid,
        request: Apply,
    ) -> Result<Saved, ApiError> {
        let project = self.work.id;
        // Recheck permission and the exact revision baseline under the same
        // lock as uploads and moves, after all potentially slow storage I/O.
        store::writer_location(&mut *self.tx, profile, project, true).await?;
        self.work.check_current(&mut self.tx).await?;
        if let Some(revision) = &request.automatic
            && !policies::unchanged(&mut self.tx, project, revision).await?
        {
            return Err(stale());
        }
        let change = request.change;
        let existing = || -> Result<Saved, ApiError> {
            Ok(Saved {
                file_id: change.file_id.ok_or_else(stale)?,
                revision_id: change.revision_id.ok_or_else(stale)?,
            })
        };
        let saved = match self.staged {
            Prepared::Import(file) => {
                files::external(
                    &mut self.tx,
                    project,
                    files::ExternalActor {
                        profile,
                        automatic: request.automatic.is_some(),
                    },
                    *file,
                    change.revision_id,
                    request.model_id,
                )
                .await?
            }
            Prepared::Unchanged => existing()?,
            Prepared::Restore(backend, file) => {
                // Unlike an immutable blob, a restore is visible immediately.
                // Serialize the final create-only write with moves and revocations.
                self.work.require_copy(&mut self.tx).await?;
                let path = format!("{}/{}", self.work.directory(), change.path);
                let hash = change.sha256.as_deref().ok_or_else(stale)?;
                timeout(
                    STORAGE_TIMEOUT,
                    backend.publish_working(&path, file, change.size, hash),
                )
                .await
                .map_err(|_| unavailable())??;
                self.tx.commit().await?;
                return existing();
            }
        };
        adopt(&mut self.tx, &self.work, &change, &saved).await?;
        super::commit(state, self.tx, project, Some(self.lease), None).await?;
        Ok(saved)
    }
}

async fn adopt(
    tx: &mut PgTransaction<'_>,
    work: &Working,
    change: &Change,
    saved: &Saved,
) -> Result<(), ApiError> {
    // A known path may advance only from the exact revision reviewed.
    // Unpublished reservations have no base; an explicit add may adopt one.
    let result = sqlx::query(
        "insert into project_working_paths (project_id,path,revision_id,copied_to,size,sha256,location_id)
         values ($1,$2,$3,$4,$5,$6,$8)
         on conflict (project_id,location_id,path) do update set revision_id=$3, copied_to=$4, size=$5, sha256=$6
         where project_working_paths.revision_id=$7 or project_working_paths.copied_to is null",
    )
    .bind(work.id)
    .bind(&change.path)
    .bind(saved.revision_id)
    .bind(work.location_revision)
    .bind(change.size as i64)
    .bind(&change.sha256)
    .bind(change.revision_id)
    .bind(work.location_id)
    .execute(&mut **tx).await?;
    if result.rows_affected() != 1 {
        return Err(stale());
    }
    if let Some(previous) = &change.previous_path {
        // A confirmed move vacates the old working copy, not its reservation.
        sqlx::query(
            "update project_working_paths set copied_to=null, size=null, sha256=null
             where project_id=$1 and location_id=$2 and path=$3 and revision_id=$4",
        )
        .bind(work.id)
        .bind(work.location_id)
        .bind(previous)
        .bind(saved.revision_id)
        .execute(&mut **tx)
        .await?;
    }
    sqlx::query("update project_files set working_path=$3 where project_id=$1 and id=$2")
        .bind(work.id)
        .bind(saved.file_id)
        .bind(&change.path)
        .execute(&mut **tx)
        .await?;
    Ok(())
}
