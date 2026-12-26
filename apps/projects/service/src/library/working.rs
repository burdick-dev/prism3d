//! Publication projects committed revisions into a working directory. Only
//! explicit reconciliation reads editable bytes back into immutable history.
mod external;
mod manifest;
pub(super) mod paths;
mod queries;

use std::fs::File;

use axum::extract::rejection::PathRejection;
use axum::extract::{DefaultBodyLimit, Path, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use sea_query::{Expr, ExprTrait, Func, JoinType, OnConflict, Query, SelectStatement};
use serde::{Deserialize, Serialize};
use tokio::time::timeout;
use uuid::Uuid;

use super::{ApiError, Lease, Library, STORAGE_TIMEOUT, settings, storage::Backend, store};
use crate::Profile;
use crate::database::{Engine, Pool, Transaction, query_pool, query_tx};
use crate::three_mf::Limits;
pub(crate) use paths::SupportFolders;

type ProjectPath = Result<Path<Uuid>, PathRejection>;
type Incoming = Option<(Uuid, File)>;

const DIRECTORIES: &str = "project_working_directories";
const WORKING_PATHS: &str = "project_working_paths";
const REVISIONS: &str = "project_file_revisions";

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
    let Path(id) = path.map_err(|_rejection| ApiError::not_found())?;
    let query = project_receipt(id, profile.0, JoinType::LeftJoin)
        .columns([
            ("p", "title"),
            ("p", "location_id"),
            ("p", "location_revision"),
        ])
        .expr_as(Expr::col(("w", "project_id")).is_not_null(), "published")
        .expr_as(Expr::col(("p", "working_generation")), "generation")
        .expr_as(
            Expr::case(
                Expr::col(("w", "generation")).equals(("p", "working_generation")),
                Expr::col(("w", "manifest")),
            ),
            "current",
        )
        .take();
    let receipt: DirectoryReceipt = query_pool!(&state.pool, query, query_as_with, fetch_optional)?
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
    let Path(id) = path.map_err(|_rejection| ApiError::not_found())?;
    let query = project_receipt(id, profile.0, JoinType::InnerJoin)
        .column(("w", "manifest"))
        .take();
    let bytes: Vec<u8> = query_pool!(&state.pool, query, query_scalar_with, fetch_optional)?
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

fn project_receipt(id: Uuid, profile: Uuid, directory_join: JoinType) -> SelectStatement {
    Query::select()
        .from_as("projects", "p")
        .join_as(
            JoinType::InnerJoin,
            "project_members",
            "m",
            Expr::col(("m", "project_id")).equals(("p", "id")),
        )
        .join_as(
            directory_join,
            DIRECTORIES,
            "w",
            Expr::col(("w", "project_id"))
                .equals(("p", "id"))
                .and(Expr::col(("w", "location_revision")).equals(("p", "location_revision"))),
        )
        .and_where(Expr::col(("p", "id")).eq(id))
        .and_where(Expr::col(("m", "profile_id")).eq(profile))
        .take()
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
    let Path(id) = path.map_err(|_rejection| ApiError::not_found())?;
    store::writer_location(&state.pool, profile.0, id, false).await?;
    refresh(&state, id, Some(profile.0), None, None).await?;
    status(State(state), profile, Ok(Path(id))).await
}

/// Mark the authoritative write and its publication obligation together.
/// Never hold a project, membership or settings edit lock during a copy.
pub(super) async fn commit(
    state: &Library,
    tx: Transaction<'_>,
    id: Uuid,
    lease: Option<Lease>,
    incoming: Incoming,
) -> Result<(), ApiError> {
    commit_guarded(state, tx, id, lease, incoming, ()).await
}

/// Keep short-lived policy protection only through the binding commit,
/// never over the subsequent working-directory publication.
pub(super) async fn commit_guarded(
    state: &Library,
    mut tx: Transaction<'_>,
    id: Uuid,
    lease: Option<Lease>,
    incoming: Incoming,
    guard: impl Send,
) -> Result<(), ApiError> {
    let support_folders = serde_json::to_value(state.support_folders.as_ref())
        .map_err(ApiError::internal_cause("encode working support folders"))?;
    let generation = Expr::col("working_generation");
    let folders = Expr::case(generation.clone().eq(0_i64), support_folders)
        .finally(Expr::col("support_folders"));
    let query = Query::update()
        .table("projects")
        .value("working_generation", generation.add(1_i64))
        .value("support_folders", folders)
        .and_where(Expr::col("id").eq(id))
        .take();
    query_tx!(&mut tx, query, query_with, execute)?;
    tx.commit().await?;
    drop(guard);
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
        .map_err(ApiError::storage_cause(
            "time out preparing working directory",
        ))?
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
    license_url: Option<String>,
    ready: bool,
}

impl Working {
    fn directory(&self) -> String {
        paths::directory(&self.title, self.id)
    }

    async fn load(tx: &mut Transaction<'_>, id: Uuid) -> Result<Self, ApiError> {
        let query = queries::working_record(tx.engine(), id);
        Ok(query_tx!(tx, query, query_as_with, fetch_one)?)
    }

    async fn check_current(&self, tx: &mut Transaction<'_>) -> Result<(), ApiError> {
        let query = Query::select()
            .expr(
                Expr::col("working_generation")
                    .eq(self.generation)
                    .and(Expr::col("location_revision").eq(self.location_revision)),
            )
            .from("projects")
            .and_where(Expr::col("id").eq(self.id))
            .take();
        let current: bool = query_tx!(tx, query, query_scalar_with, fetch_one)?;
        if !current {
            return Err(ApiError(
                StatusCode::CONFLICT,
                "The project changed. Retry the working directory update.",
            ));
        }
        Ok(())
    }

    async fn record(&self, tx: &mut Transaction<'_>, bytes: Vec<u8>) -> Result<(), ApiError> {
        let payload = ["location_revision", "generation", "manifest"];
        let query = Query::insert()
            .into_table(DIRECTORIES)
            .columns(["project_id"].into_iter().chain(payload))
            .values_panic([
                Expr::val(self.id),
                Expr::val(self.location_revision),
                Expr::val(self.generation),
                Expr::val(bytes),
            ])
            .on_conflict(
                OnConflict::column("project_id")
                    .update_columns(payload)
                    .to_owned(),
            )
            .take();
        query_tx!(tx, query, query_with, execute)?;
        Ok(())
    }
}

struct Publication<'a> {
    work: &'a Working,
    pool: &'a Pool,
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
    let _publisher = state.pool.publisher(id).await;
    let mut tx = state.pool.begin().await?;
    lock_publisher(&mut tx, id).await?;
    let work = Working::load(&mut tx, id).await?;
    if let Some(profile) = writer {
        store::writer_location(&mut tx, profile, id, false).await?;
    }
    if work.ready {
        return Ok(());
    }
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
    let mut bytes = manifest.bytes()?;
    work.check_current(&mut tx).await?;
    let directory = work.directory();
    bytes = tx
        .during_io(async {
            if let Err(error) = backend
                .publish_manifest(&directory, bytes.clone(), id, work.generation)
                .await
            {
                // #526 briefly wrote the URL into the summary. A crash before record()
                // can leave that exact document in storage. Never write the variant.
                if error.0 != StatusCode::CONFLICT {
                    return Err(error);
                }
                bytes = manifest
                    .interim_bytes(work.license_url.as_deref())
                    .ok_or(error)?;
                backend.verify_manifest(&directory, &bytes).await?;
            }
            Ok(bytes)
        })
        .await?;
    if tx.engine() == Engine::Sqlite {
        work.check_current(&mut tx).await?;
    }
    work.record(&mut tx, bytes).await?;
    tx.commit().await?;
    Ok(())
}

async fn lock_publisher(tx: &mut Transaction<'_>, id: Uuid) -> Result<(), sqlx::Error> {
    if tx.engine() == Engine::Sqlite {
        return Ok(()); // The local publisher guard was acquired before beginning the transaction.
    }
    // This transaction-scoped PostgreSQL advisory lock serializes publishers
    // without locking the project row across I/O.
    let key = Func::cust("hashtextextended")
        .arg(Func::cast_as(id, "text"))
        .arg(9_i64);
    let query = Query::select()
        .expr(Func::cust("pg_advisory_xact_lock").arg(key))
        .take();
    query_tx!(tx, query, query_with, execute)?;
    Ok(())
}
