pub mod accounting;
mod api_error;
mod artifacts;
mod bundle;
mod cleanup;
mod credit;
mod download;
mod files;
mod grouped;
mod inbox;
mod intake;
mod managed;
mod mesh;
mod models;
mod moves;
mod original;
mod policies;
mod presentation;
mod settings;
mod slots;
mod snapshots;
mod storage;
mod store;
mod transfer;
mod upload;
mod worker;
mod working;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use crate::database::Pool;
use axum::extract::rejection::PathRejection;
use axum::extract::{DefaultBodyLimit, Path, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::routing::{get, post, put};
use axum::{Json, Router};
use serde::Serialize;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use url::Url;
use uuid::Uuid;

use api_error::{ApiError, TRANSFERS_BUSY};
pub use artifacts::protected_input::LooseInput;
pub use cleanup::Cleanup;
pub(crate) use inbox::Inboxes;
pub use managed::{BindError as ManagedStorageBindError, ManagedStorage, PROJECTS_OWNER};
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub use moves::tiering::{ProjectTierOutcome, ProjectTierStatus, ProjectTierStep, ProjectTiering};
pub(crate) use settings::{StorageKey, register_deployment};
pub(crate) use storage::Storage;
use store::Project;
pub(crate) use working::SupportFolders;

use crate::Profile;
use crate::three_mf::Limits;
use presentation::{Backfills, Discovery};

const CONCURRENT_TRANSFERS: usize = 2;
const CONCURRENT_COVERS: usize = 8;
const STORAGE_TIMEOUT: Duration = Duration::from_secs(180);

#[derive(Clone)]
pub(crate) struct Library {
    pool: Pool,
    storage: Storage,
    storage_key: Option<StorageKey>,
    storage_roots: Arc<BTreeMap<String, PathBuf>>,
    managed_storage: Option<ManagedStorage>,
    support_folders: Arc<SupportFolders>,
    inboxes: Inboxes,
    slots: Arc<Semaphore>,
    scan_slots: Arc<Semaphore>,
    cover_slots: Arc<Semaphore>,
    backfills: Backfills,
    limits: Limits,
}

type Lease = Arc<OwnedSemaphorePermit>;

struct Import {
    mode: intake::Mode,
    method: &'static str,
    import_id: Uuid,
    location_id: Option<Uuid>,
    title: Option<String>,
    source_url: Option<String>,
    creator: Option<String>,
    license: Option<String>,
    file_name: String,
    discovery: Option<Discovery>,
}

impl Library {
    pub(crate) fn new(pool: Pool, config: &crate::Config) -> Self {
        Self {
            pool,
            storage: config.storage.clone(),
            storage_key: config.storage_key.clone(),
            storage_roots: Arc::new(config.storage_roots.clone()),
            managed_storage: config.managed_storage.clone(),
            support_folders: Arc::new(config.support_folders.clone()),
            inboxes: config.inboxes.clone(),
            slots: Arc::new(Semaphore::new(CONCURRENT_TRANSFERS)),
            // Opening a detail page must not consume upload/download capacity.
            scan_slots: Arc::new(Semaphore::new(2)),
            cover_slots: Arc::new(Semaphore::new(CONCURRENT_COVERS)),
            backfills: Backfills::default(),
            limits: Limits::default(),
        }
    }

    fn begin_transfer(&self) -> Result<Lease, ApiError> {
        slots::take(&self.slots, TRANSFERS_BUSY)
    }
}

// These multipart handlers stream originals to disk under a transfer
// lease and timeout. Text fields, plans and archive expansion stay bounded.
fn uploads() -> Router<Library> {
    Router::new()
        .route(
            "/api/projects/artifacts",
            post(artifacts::upload).get(artifacts::lifecycle::list),
        )
        .route("/api/projects/library", post(intake::listing))
        .route("/api/projects/library/local", post(intake::local))
        .route("/api/projects/library/{id}/files", post(files::save))
        .route("/api/projects/library/grouped", post(grouped::import))
        .layer(DefaultBodyLimit::disable())
}

fn public_routes() -> Router<Library> {
    uploads()
        .route("/api/projects/artifacts/{id}", get(artifacts::detail))
        .route(
            "/api/projects/artifacts/{id}/original",
            get(artifacts::original),
        )
        .route(
            "/api/projects/artifacts/{id}/retention",
            get(artifacts::lifecycle::show)
                .put(artifacts::lifecycle::decide)
                .layer(DefaultBodyLimit::max(4096)),
        )
        .route("/api/projects/library", get(list))
        .merge(grouped::routes())
        .route(
            "/api/projects/library/receipts/{import_id}",
            get(intake::receipt),
        )
        .route("/api/projects/inbox", get(inbox::list))
        .route("/api/projects/library/{id}", get(detail))
        .route("/api/projects/library/{id}/usage", get(accounting::usage))
        .route(
            "/api/projects/library/{id}/revisions/{revision}/usage",
            get(accounting::usage),
        )
        .merge(working::routes())
        .merge(policies::routes())
        .merge(snapshots::routes())
        .route("/api/projects/library/{id}/files", get(files::list))
        .route(
            "/api/projects/library/{id}/models",
            post(models::create).layer(DefaultBodyLimit::max(16 * 1024)),
        )
        .route(
            "/api/projects/library/{id}/models/{model}",
            put(models::rename).layer(DefaultBodyLimit::max(16 * 1024)),
        )
        .route(
            "/api/projects/library/{id}/files/{file}/model",
            put(models::assign).layer(DefaultBodyLimit::max(16 * 1024)),
        )
        .route(
            "/api/projects/library/{id}/revisions/{revision}/inputs",
            put(files::record_inputs).layer(DefaultBodyLimit::max(16 * 1024)),
        )
        .merge(placement_routes())
        .route(
            "/api/projects/library/{id}/move",
            post(moves::move_project).layer(DefaultBodyLimit::max(16 * 1024)),
        )
        .route("/api/projects/library/{id}/cover", get(presentation::cover))
        .route(
            "/api/projects/library/{id}/revisions/{revision_id}/download",
            get(download::revision),
        )
        .route(
            "/api/projects/library/{id}/revisions/{revision_id}/original",
            get(download::original),
        )
        .route(
            "/api/projects/library/{id}/revisions/{revision}/mesh",
            get(mesh::preview),
        )
        .route(
            "/api/projects/storage/destinations",
            get(settings::destinations),
        )
        .merge(settings::admin_routes())
        .route(
            "/api/projects/storage/settings",
            get(settings::get)
                .put(settings::put)
                .route_layer(axum::middleware::from_fn(require_admin))
                .layer(DefaultBodyLimit::max(16 * 1024)),
        )
        .method_not_allowed_fallback(|| async {
            ApiError(StatusCode::METHOD_NOT_ALLOWED, "Method not allowed.")
        })
        .layer(axum::middleware::from_fn(crate::no_store))
}

fn placement_routes() -> Router<Library> {
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    return moves::tiering::placement::routes();
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    Router::new()
}

pub(crate) fn routes(library: Library) -> (Router, Router, Cleanup) {
    let staging = artifacts::staging::routes().with_state(library.clone());
    let cleanup = Cleanup::new(library.clone());
    (public_routes().with_state(library), staging, cleanup)
}

/// The private proxy (or the standalone host) must assert administration
/// separately from the profile. Project membership never grants it.
async fn require_admin(
    profile: Profile,
    mut request: axum::extract::Request,
    next: axum::middleware::Next,
) -> axum::response::Response {
    let mut roles = request.headers().get_all("x-prism3d-role").iter();
    if !roles.next().is_some_and(|role| role == "admin") || roles.next().is_some() {
        return ApiError(
            StatusCode::FORBIDDEN,
            "Only Admins can manage workshop settings.",
        )
        .into_response();
    }
    request
        .extensions_mut()
        .insert(StorageSettingsAdmin(profile));
    next.run(request).await
}

/// Request-local role proof from the private release admission boundary.
#[derive(Clone, Copy)]
struct StorageSettingsAdmin(Profile);

#[derive(Serialize)]
struct List {
    storage_configured: bool,
    projects: Vec<Project>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    inboxes: Vec<String>,
}

async fn list(
    State(state): State<Library>,
    profile: Profile,
) -> Result<impl IntoResponse, ApiError> {
    let list = List {
        storage_configured: settings::configured(&state).await?,
        projects: store::list(&state.pool, profile.0).await?,
        inboxes: state.inboxes.names(profile),
    };
    Ok(([(intake::SCOPE, profile.0.to_string())], Json(list)))
}

async fn detail(
    State(state): State<Library>,
    profile: Profile,
    path: Result<Path<Uuid>, PathRejection>,
) -> Result<Json<Project>, ApiError> {
    let Path(id) = path.map_err(|_rejection| ApiError::not_found())?;
    let project = store::get(&state.pool, profile.0, id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    Ok(Json(
        presentation::hydrate(&state, profile.0, project).await,
    ))
}

async fn with_codec<T: Send + 'static>(
    lease: impl Send + 'static,
    job: impl FnOnce() -> Result<T, ApiError> + Send + 'static,
) -> Result<T, ApiError> {
    let task = worker::run(lease, "process project file", job);
    tokio::time::timeout(upload::UPLOAD_TIMEOUT, task)
        .await
        .map_err(|_elapsed| {
            ApiError(
                StatusCode::SERVICE_UNAVAILABLE,
                "File processing timed out.",
            )
        })??
}

pub(crate) fn credential_free_http_url(value: &str) -> Option<Url> {
    let (_, rest) = value.split_once("://")?;
    let authority = rest.split(['/', '?', '#']).next()?;
    if !has_plain_authority(authority) || value.chars().any(forbidden_url_character) {
        return None;
    }
    Url::parse(value).ok().filter(is_credential_free_web_url)
}

fn has_plain_authority(authority: &str) -> bool {
    // URL parsing canonicalizes some inputs (including empty userinfo). Check
    // the original spelling too, since that is the provenance we will display.
    !authority.is_empty() && !authority.contains('@')
}

fn forbidden_url_character(character: char) -> bool {
    character == '\\' || character.is_control() || character.is_whitespace()
}

fn is_credential_free_web_url(url: &Url) -> bool {
    matches!(url.scheme(), "http" | "https")
        && url.has_host()
        && url.username().is_empty()
        && url.password().is_none()
}

#[cfg(test)]
use api_error::{PROCESSING_UNAVAILABLE, REQUEST_FAILED, STORAGE_UNAVAILABLE};

#[cfg(test)]
mod tests;
