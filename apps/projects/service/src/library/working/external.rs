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
use sea_query::{Expr, ExprTrait, OnConflict, PostgresQueryBuilder, Query};
use sea_query_sqlx::SqlxBinder;
use serde::{Deserialize, Serialize};
use sqlx::{AssertSqlSafe, PgTransaction};
use tokio::time::timeout;
use uuid::Uuid;

use super::{
    ApiError, Library, ProjectPath, Publication, WORKING_PATHS, Working, manifest::Manifest,
    queries,
};
use crate::Profile;
use crate::library::{
    STORAGE_TIMEOUT, files, files::Saved, original::StagedFile, policies, settings, slots,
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
        .map_err(ApiError::internal_cause("read working directory receipt"))
}

const SCANS_BUSY: ApiError = ApiError(
    StatusCode::SERVICE_UNAVAILABLE,
    "Working directory scans are busy. Try again shortly.",
);
const TIMED_OUT: &str = "time out scanning working directory";

pub(super) fn stale() -> ApiError {
    ApiError(
        StatusCode::CONFLICT,
        "The project or working files changed. Scan again before continuing.",
    )
}

pub(in crate::library) async fn scan(
    State(state): State<Library>,
    profile: Profile,
    path: ProjectPath,
    body: Result<Json<super::Prepare>, JsonRejection>,
) -> Result<Json<Scan>, ApiError> {
    let Path(id) = path.map_err(|_rejection| ApiError::not_found())?;
    let Json(_) = body.map_err(|_rejection| ApiError::invalid("Send an empty JSON object."))?;
    timeout(STORAGE_TIMEOUT, inspect(&state, profile.0, id, None))
        .await
        .map_err(ApiError::storage_cause(TIMED_OUT))?
        .map(|review| Json(review.scan))
}

pub(in crate::library) async fn apply(
    State(state): State<Library>,
    profile: Profile,
    path: ProjectPath,
    body: Result<Json<Apply>, JsonRejection>,
) -> Result<Json<Saved>, ApiError> {
    let Path(id) = path.map_err(|_rejection| ApiError::not_found())?;
    let Json(request) = body.map_err(|_rejection| ApiError::invalid("Choose a scanned change."))?;
    let review = timeout(
        STORAGE_TIMEOUT,
        inspect(&state, profile.0, id, Some(&request)),
    )
    .await
    .map_err(ApiError::storage_cause(TIMED_OUT))??;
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
        None => slots::take(&state.scan_slots, SCANS_BUSY)?,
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
    let (sql, args) = queries::current_manifest(&work).build_sqlx(PostgresQueryBuilder);
    let document: Vec<u8> = sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(stale)?;
    let scan = inventory(&mut tx, &publication, &document).await?;
    let staged = if let Some(request) = request {
        let quiet = scan.validate(request)?;
        request
            .change
            .prepare(&mut tx, &mut publication, &document, quiet)
            .await?
    } else {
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
    let (sql, args) = queries::tracked_copies(work).build_sqlx(PostgresQueryBuilder);
    let mut tracked: Vec<Tracked> = sqlx::query_as_with(AssertSqlSafe(sql), args)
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
        file.store(publication.backend, &publication.lease).await?;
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
                let path = format!("{}/{}", self.work.directory(), change.path);
                let hash = change.sha256.as_deref().ok_or_else(stale)?;
                timeout(
                    STORAGE_TIMEOUT,
                    backend.publish_working(&path, file, change.size, hash),
                )
                .await
                .map_err(ApiError::storage_cause(TIMED_OUT))??;
                self.tx.commit().await?;
                return existing();
            }
        };
        adopt(&mut self.tx, &self.work, &change, &saved).await?;
        settings::confirm_managed(state, self.work.location_id).await?;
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
    let size =
        i64::try_from(change.size).map_err(ApiError::internal_cause("record adopted file size"))?;
    // A known path may advance only from the exact revision reviewed.
    // Unpublished reservations have no base; an explicit add may adopt one.
    let (sql, args) = Query::insert()
        .into_table(WORKING_PATHS)
        .columns([
            "project_id",
            "path",
            "revision_id",
            "copied_to",
            "size",
            "sha256",
            "location_id",
        ])
        .values_panic([
            Expr::val(work.id),
            Expr::val(change.path.as_str()),
            Expr::val(saved.revision_id),
            Expr::val(work.location_revision),
            Expr::val(size),
            Expr::val(change.sha256.as_deref()),
            Expr::val(work.location_id),
        ])
        .on_conflict(
            OnConflict::columns(["project_id", "location_id", "path"])
                .update_columns(["revision_id", "copied_to", "size", "sha256"])
                .action_and_where(
                    Expr::col((WORKING_PATHS, "revision_id"))
                        .eq(change.revision_id)
                        .or(Expr::col((WORKING_PATHS, "copied_to")).is_null()),
                )
                .to_owned(),
        )
        .build_sqlx(PostgresQueryBuilder);
    let result = sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(&mut **tx)
        .await?;
    if result.rows_affected() != 1 {
        return Err(stale());
    }
    if let Some(previous) = &change.previous_path {
        // A confirmed move vacates the old working copy, not its reservation.
        let (sql, args) = Query::update()
            .table(WORKING_PATHS)
            .value("copied_to", Expr::null())
            .value("size", Expr::null())
            .value("sha256", Expr::null())
            .and_where(Expr::col("project_id").eq(work.id))
            .and_where(Expr::col("location_id").eq(work.location_id))
            .and_where(Expr::col("path").eq(previous.as_str()))
            .and_where(Expr::col("revision_id").eq(saved.revision_id))
            .build_sqlx(PostgresQueryBuilder);
        sqlx::query_with(AssertSqlSafe(sql), args)
            .execute(&mut **tx)
            .await?;
    }
    let (sql, args) = Query::update()
        .table("project_files")
        .value("working_path", change.path.as_str())
        .and_where(Expr::col("project_id").eq(work.id))
        .and_where(Expr::col("id").eq(saved.file_id))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(&mut **tx)
        .await?;
    Ok(())
}
