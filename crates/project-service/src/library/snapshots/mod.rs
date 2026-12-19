//! A snapshot selects saved revisions. Neither capture nor comparison reads
//! working copies, which may be unpublished, edited or on an offline drive.
mod capture;
mod export;
mod restore;

use axum::extract::rejection::{JsonRejection, PathRejection};
use axum::extract::{DefaultBodyLimit, Path, State};
use axum::http::StatusCode;
use axum::routing::{get, post, put};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use sqlx::{PgPool, PgTransaction};
use uuid::Uuid;

use super::{ApiError, Library, Profile, models::Model, rights, store};

type ProjectPath = Result<Path<Uuid>, PathRejection>;
type SnapshotPath = Result<Path<(Uuid, Uuid)>, PathRejection>;

pub(super) fn routes() -> Router<Library> {
    Router::new()
        .route(
            "/api/projects/library/{id}/snapshots",
            get(list).post(capture::create),
        )
        .route("/api/projects/library/{id}/snapshots/{snapshot}", get(show))
        .route(
            "/api/projects/library/{id}/snapshots/{snapshot}/download",
            get(export::download),
        )
        .route(
            "/api/projects/library/{id}/snapshots/{snapshot}/release",
            put(release),
        )
        .route(
            "/api/projects/library/{id}/snapshots/{snapshot}/restore",
            post(restore::copy),
        )
        .layer(DefaultBodyLimit::max(16 * 1024))
}

#[derive(Serialize, sqlx::FromRow)]
struct Summary {
    id: Uuid,
    name: String,
    description: Option<String>,
    created_by: Uuid,
    created_at: String,
    generation: i64,
    release: bool,
    file_count: i64,
}

#[derive(Serialize)]
struct Listing {
    snapshots: Vec<Summary>,
}

#[derive(Serialize, sqlx::FromRow)]
struct Detail {
    #[serde(flatten)]
    #[sqlx(flatten)]
    summary: Summary,
    project_id: Uuid,
    title: String,
    source_url: Option<String>,
    creator: Option<String>,
    license: Option<String>,
    #[sqlx(skip)]
    models: Vec<Model>,
    #[sqlx(skip)]
    files: Vec<Entry>,
    #[sqlx(skip)]
    dependencies: Vec<Entry>,
    #[sqlx(skip)]
    #[serde(flatten)]
    access: rights::Access,
}

#[derive(Serialize, sqlx::FromRow)]
struct Entry {
    id: Uuid,
    model_id: Option<Uuid>,
    kind: String,
    file_name: String,
    revision_id: Uuid,
    revision_number: i32,
    parent_revision_id: Option<Uuid>,
    origin: String,
    attribution: serde_json::Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    permissions: Option<serde_json::Value>,
    derivation: Option<serde_json::Value>,
    size: Option<i64>,
    sha256: Option<String>,
    #[serde(skip)]
    selected: bool,
}

async fn list(
    State(state): State<Library>,
    profile: Profile,
    path: ProjectPath,
) -> Result<Json<Listing>, ApiError> {
    let Path(project) = path.map_err(|_| ApiError::not_found())?;
    listing(&state.pool, profile.0, project).await.map(Json)
}

async fn listing(pool: &PgPool, profile: Uuid, project: Uuid) -> Result<Listing, ApiError> {
    sqlx::query("select from project_members where project_id=$1 and profile_id=$2")
        .bind(project)
        .bind(profile)
        .fetch_optional(pool)
        .await?
        .ok_or_else(ApiError::not_found)?;
    let snapshots = sqlx::query_as(
        "select s.* from project_members m
         join project_snapshot_summaries s on s.project_id=m.project_id
         where m.project_id=$1 and m.profile_id=$2 order by s.created_at desc, s.id",
    )
    .bind(project)
    .bind(profile)
    .fetch_all(pool)
    .await?;
    Ok(Listing { snapshots })
}

async fn show(
    State(state): State<Library>,
    profile: Profile,
    path: SnapshotPath,
) -> Result<Json<Detail>, ApiError> {
    let Path((project, snapshot)) = path.map_err(|_| ApiError::not_found())?;
    detail(&state.pool, profile.0, project, snapshot)
        .await
        .map(Json)
}

async fn detail(
    pool: &PgPool,
    profile: Uuid,
    project: Uuid,
    snapshot: Uuid,
) -> Result<Detail, ApiError> {
    let mut item: Detail = sqlx::query_as(
        "select v.*, s.title, s.source_url, s.creator, s.license
         from project_snapshot_summaries v join project_snapshots s on s.id=v.id
         join project_members m on m.project_id=v.project_id
         where m.profile_id=$1 and v.project_id=$2 and v.id=$3",
    )
    .bind(profile)
    .bind(project)
    .bind(snapshot)
    .fetch_optional(pool)
    .await?
    .ok_or_else(ApiError::not_found)?;
    item.models = sqlx::query_as(
        "select model_id as id, name from project_snapshot_models
         where snapshot_id=$1 order by lower(name), model_id",
    )
    .bind(snapshot)
    .fetch_all(pool)
    .await?;
    let entries: Vec<Entry> = sqlx::query_as(
        "select e.selected, e.file_id as id, e.model_id, f.kind,
                coalesce(r.original->>'file_name', f.file_name) as file_name,
                e.revision_id, r.revision_number, r.parent_revision_id, r.origin, a.attribution, a.permissions,
                l.derivation, (r.original->>'size')::bigint as size, r.original->>'sha256' as sha256
         from project_snapshot_entries e join project_files f on f.id=e.file_id
         join project_file_revisions r on r.id=e.revision_id
         join project_revision_attribution a on a.revision_id=r.id
         left join project_revision_lineage l on l.revision_id=e.derivation_id
         where e.snapshot_id=$1 order by lower(f.file_name), f.id, r.revision_number",
    )
    .bind(snapshot)
    .fetch_all(pool)
    .await?;
    (item.files, item.dependencies) = entries.into_iter().partition(|entry| entry.selected);
    let mut db = pool.acquire().await?;
    item.access = rights::snapshot(&mut db, project, profile, snapshot).await?;
    Ok(item)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Release {}

async fn release(
    State(state): State<Library>,
    profile: Profile,
    path: SnapshotPath,
    body: Result<Json<Release>, JsonRejection>,
) -> Result<Json<Summary>, ApiError> {
    let Path((project, snapshot)) = path.map_err(|_| ApiError::not_found())?;
    let mut tx = store::lock_writer(&state.pool, profile.0, project).await?;
    let Json(Release {}) = body.map_err(|_| ApiError::invalid("Send an empty release request."))?;
    let result = mark_release(&mut tx, project, snapshot, profile.0).await?;
    tx.commit().await?;
    Ok(Json(result))
}

async fn mark_release(
    tx: &mut PgTransaction<'_>,
    project: Uuid,
    snapshot: Uuid,
    profile: Uuid,
) -> Result<Summary, ApiError> {
    sqlx::query(
        "update project_snapshots set released_by=$3
         where project_id=$1 and id=$2 and released_by is null",
    )
    .bind(project)
    .bind(snapshot)
    .bind(profile)
    .execute(&mut **tx)
    .await?;
    summary(tx, project, snapshot).await
}

async fn summary(
    tx: &mut PgTransaction<'_>,
    project: Uuid,
    snapshot: Uuid,
) -> Result<Summary, ApiError> {
    sqlx::query_as("select * from project_snapshot_summaries where project_id=$1 and id=$2")
        .bind(project)
        .bind(snapshot)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or_else(ApiError::not_found)
}

fn label(value: &str, limit: usize, message: &'static str) -> Result<String, ApiError> {
    let name = value.trim();
    if !(1..=limit).contains(&name.chars().count()) || name.chars().any(char::is_control) {
        return Err(ApiError::invalid(message));
    }
    Ok(name.to_owned())
}

fn conflict(message: &'static str) -> ApiError {
    ApiError(StatusCode::CONFLICT, message)
}
