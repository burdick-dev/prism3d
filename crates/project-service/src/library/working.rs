//! Publication projects committed revisions into a working directory. Only
//! explicit reconciliation reads editable bytes back into immutable history.
mod external;
mod manifest;
pub(super) mod paths;

use std::fs::File;

use axum::extract::rejection::PathRejection;
use axum::extract::{DefaultBodyLimit, Path, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use sqlx::PgTransaction;
use tokio::time::timeout;
use uuid::Uuid;

use super::{ApiError, Lease, Library, STORAGE_TIMEOUT, settings, storage::Backend, store};
use crate::Profile;
use crate::three_mf::Limits;
pub(crate) use paths::SupportFolders;

type ProjectPath = Result<Path<Uuid>, PathRejection>;
type Incoming = Option<(Uuid, File)>;

pub(super) fn routes() -> Router<Library> {
    Router::new()
        .route(
            "/api/projects/library/{id}/working-directory",
            get(status).post(prepare).layer(DefaultBodyLimit::max(1024)),
        )
        .route("/api/projects/library/{id}/project.json", get(download))
        .route(
            "/api/projects/library/{id}/external-changes/scan",
            post(external::scan).layer(DefaultBodyLimit::max(1024)),
        )
        .route(
            "/api/projects/library/{id}/external-changes/apply",
            post(external::apply).layer(DefaultBodyLimit::max(16 * 1024)),
        )
}

#[derive(Serialize)]
pub(super) struct Status {
    directory: String,
    location_id: Uuid,
    location_revision: Uuid,
    generation: i64,
    ready: bool,
    published: bool,
    files: Vec<PublishedFile>,
}

#[derive(Deserialize, Serialize)]
struct PublishedFile {
    id: Uuid,
    revision_id: Uuid,
    path: String,
}

#[derive(sqlx::FromRow)]
struct DirectoryReceipt {
    title: String,
    location_id: Uuid,
    location_revision: Uuid,
    generation: i64,
    published: bool,
    current: Option<Vec<u8>>,
}

pub(super) async fn status(
    State(state): State<Library>,
    profile: Profile,
    path: ProjectPath,
) -> Result<Json<Status>, ApiError> {
    let Path(id) = path.map_err(|_| ApiError::not_found())?;
    let receipt: DirectoryReceipt = sqlx::query_as(
        "select p.title, p.location_id, p.location_revision, w.project_id is not null as published,
                p.working_generation as generation,
                case when w.generation=p.working_generation then w.manifest end as current
         from projects p join project_members m on m.project_id=p.id
         left join project_working_directories w on w.project_id=p.id and w.location_revision=p.location_revision
         where p.id=$1 and m.profile_id=$2",
    )
    .bind(id)
    .bind(profile.0)
    .fetch_optional(&state.pool)
    .await?
    .ok_or_else(ApiError::not_found)?;
    // Never list unreviewed storage contents or show old path reservations
    // as current after a move, new revision or model reassignment.
    let baseline = receipt
        .current
        .as_deref()
        .map(external::baseline)
        .transpose()?;
    Ok(Json(Status {
        directory: paths::directory(&receipt.title, id),
        location_id: receipt.location_id,
        location_revision: receipt.location_revision,
        generation: receipt.generation,
        ready: baseline.is_some(),
        published: receipt.published,
        files: baseline.map(|entry| entry.files).unwrap_or_default(),
    }))
}

pub(super) async fn download(
    State(state): State<Library>,
    profile: Profile,
    path: ProjectPath,
) -> Result<Response, ApiError> {
    let Path(id) = path.map_err(|_| ApiError::not_found())?;
    let bytes: Vec<u8> = sqlx::query_scalar(
        "select w.manifest from projects p join project_members m on m.project_id=p.id
         join project_working_directories w on w.project_id=p.id and w.location_revision=p.location_revision
         where p.id=$1 and m.profile_id=$2",
    )
    .bind(id)
    .bind(profile.0)
    .fetch_optional(&state.pool)
    .await?
    .ok_or_else(ApiError::not_found)?;
    Ok((
        [
            (header::CONTENT_TYPE, "application/json"),
            (
                header::CONTENT_DISPOSITION,
                "attachment; filename=\"project.json\"",
            ),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ],
        bytes,
    )
        .into_response())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Prepare {}

pub(super) async fn prepare(
    State(state): State<Library>,
    profile: Profile,
    path: ProjectPath,
    Json(_): Json<Prepare>,
) -> Result<Json<Status>, ApiError> {
    let Path(id) = path.map_err(|_| ApiError::not_found())?;
    store::writer_location(&state.pool, profile.0, id, false).await?;
    refresh(&state, id, Some(profile.0), None, None).await?;
    status(State(state), profile, Ok(Path(id))).await
}

/// Mark the authoritative write and its publication obligation together.
/// Never hold a project, membership or settings edit lock during a copy.
pub(super) async fn commit(
    state: &Library,
    mut tx: PgTransaction<'_>,
    id: Uuid,
    lease: Option<Lease>,
    incoming: Incoming,
) -> Result<(), ApiError> {
    sqlx::query(
        "update projects set working_generation=working_generation+1,
         support_folders=case when working_generation=0 then $2 else support_folders end where id=$1",
    )
    .bind(id)
    .bind(sqlx::types::Json(state.support_folders.as_ref()))
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    if let Err(error) = refresh(state, id, None, lease, incoming).await {
        tracing::warn!(
            status = error.0.as_u16(),
            "Working directory update pending"
        );
    }
    Ok(())
}

async fn refresh(
    state: &Library,
    id: Uuid,
    writer: Option<Uuid>,
    lease: Option<Lease>,
    incoming: Incoming,
) -> Result<(), ApiError> {
    let lease = match lease {
        Some(lease) => lease,
        None => state.begin_transfer()?,
    };
    timeout(STORAGE_TIMEOUT, publish(state, id, writer, lease, incoming))
        .await
        .map_err(|_| ApiError::storage("time out preparing working directory"))?
}

#[derive(sqlx::FromRow)]
struct Working {
    id: Uuid,
    title: String,
    location_id: Uuid,
    location_revision: Uuid,
    generation: i64,
    folders: sqlx::types::Json<SupportFolders>,
    source_url: Option<String>,
    creator: Option<String>,
    license: Option<String>,
    ready: bool,
}

impl Working {
    fn directory(&self) -> String {
        paths::directory(&self.title, self.id)
    }

    async fn load(tx: &mut PgTransaction<'_>, id: Uuid) -> Result<Self, ApiError> {
        Ok(sqlx::query_as(
            "select p.id, p.title, p.location_id, p.location_revision,
                    p.working_generation as generation, p.support_folders as folders,
                    r.source_url, coalesce(r.creator, details.embedded->>'creator') as creator,
                    coalesce(r.license, details.embedded->>'license') as license,
                    coalesce(w.generation=p.working_generation and w.location_revision=p.location_revision,false) as ready
             from projects p join project_files f on f.project_id=p.id
             join project_file_revisions r on r.file_id=f.id
             join project_imports i on i.revision_id=r.id
             left join project_revision_presentations details on details.revision_id=r.id
             left join project_working_directories w on w.project_id=p.id
             where p.id=$1",
        ).bind(id).fetch_one(&mut **tx).await?)
    }

    async fn check_current(&self, tx: &mut PgTransaction<'_>) -> Result<(), ApiError> {
        let (current, withheld): (bool, bool) = sqlx::query_as(
            "select working_generation=$2 and location_revision=$3,
                exists (select from project_files f
                    join project_file_revisions r on r.file_id=f.id
                    join project_revision_attribution a on a.revision_id=r.id
                    where f.project_id=$1 and a.permissions is not null
                      and not (a.permissions @> '{\"in_scope\":true,\"uses\":{\"editable_copy\":\"allowed\"}}'))
             from projects where id=$1",
        )
        .bind(self.id)
        .bind(self.generation)
        .bind(self.location_revision)
        .fetch_one(&mut **tx)
        .await?;
        if !current {
            return Err(ApiError(
                StatusCode::CONFLICT,
                "The project changed. Retry the working directory update.",
            ));
        }
        if withheld {
            return Err(ApiError(
                StatusCode::FORBIDDEN,
                "Review permission to publish editable copies for this location and audience.",
            ));
        }
        Ok(())
    }

    async fn require_copy(&self, tx: &mut PgTransaction<'_>) -> Result<(), ApiError> {
        // Never publish an unreviewed head alongside reviewed files, even
        // when it is a later edit of the project's only reviewed revision.
        let mixed: bool = sqlx::query_scalar(
            "select exists (
                select from project_files f join project_file_revisions r on r.file_id=f.id
                join project_revision_credits c on c.revision_id=r.id
                where f.project_id=$1 and c.review_id is not null
             ) and exists (
                select from project_files f join lateral (
                    select id from project_file_revisions where file_id=f.id
                    order by revision_number desc limit 1
                ) head on true left join project_revision_credits c on c.revision_id=head.id
                where f.project_id=$1 and c.review_id is null
             )",
        )
        .bind(self.id)
        .fetch_one(&mut **tx)
        .await?;
        if mixed {
            return Err(ApiError(
                StatusCode::FORBIDDEN,
                "Review each current revision before publishing editable copies.",
            ));
        }
        Ok(())
    }

    async fn record(&self, tx: &mut PgTransaction<'_>, bytes: Vec<u8>) -> Result<(), ApiError> {
        sqlx::query(
            "insert into project_working_directories (project_id, location_revision, generation, manifest)
             values ($1, $2, $3, $4)
             on conflict (project_id) do update set location_revision=excluded.location_revision,
                    generation=excluded.generation, manifest=excluded.manifest",
        ).bind(self.id).bind(self.location_revision).bind(self.generation).bind(bytes)
        .execute(&mut **tx).await?;
        Ok(())
    }
}

struct Publication<'a> {
    work: &'a Working,
    pool: &'a sqlx::PgPool,
    backend: &'a Backend,
    limits: Limits,
    lease: Lease,
    incoming: Incoming,
}

async fn publish(
    state: &Library,
    id: Uuid,
    writer: Option<Uuid>,
    lease: Lease,
    incoming: Incoming,
) -> Result<(), ApiError> {
    let mut tx = state.pool.begin().await?;
    // Serialize only publishers. Scans check the generation before and after I/O.
    sqlx::query("select pg_advisory_xact_lock(hashtextextended($1::uuid::text, 9))")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    let work = Working::load(&mut tx, id).await?;
    if let Some(profile) = writer {
        store::writer_location(&mut *tx, profile, id, false).await?;
    }
    if work.ready {
        return Ok(());
    }
    super::rights::reserve_copy(&mut tx, id).await?;
    settings::reserve(&mut tx, work.location_id).await?;
    let mut manifest = manifest::Manifest::load(&mut tx, &work).await?;
    // No inconsistent mix of model names, assignments and revisions may be
    // copied, especially if a move switched locations between the reads.
    work.check_current(&mut tx).await?;
    let backend = settings::backend(&mut tx, state, work.location_id).await?;
    let mut publication = Publication {
        work: &work,
        pool: &state.pool,
        backend: &backend,
        limits: state.limits,
        lease,
        incoming,
    };
    manifest.publish(&mut publication, &mut tx).await?;
    let bytes = manifest.bytes()?;
    work.check_current(&mut tx).await?;
    backend
        .publish_manifest(&work.directory(), bytes.clone(), id, work.generation)
        .await?;
    work.record(&mut tx, bytes).await?;
    tx.commit().await?;
    Ok(())
}
