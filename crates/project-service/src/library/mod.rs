mod inbox;
mod moves;
mod presentation;
mod settings;
mod storage;
mod store;
mod upload;

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{Seek, SeekFrom};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use axum::body::Body;
use axum::extract::multipart::MultipartRejection;
use axum::extract::rejection::PathRejection;
use axum::extract::{DefaultBodyLimit, Multipart, Path, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use futures_util::StreamExt;
use serde::Serialize;
use sqlx::PgPool;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use tokio_util::io::ReaderStream;
use url::Url;
use uuid::Uuid;

pub(crate) use inbox::Inboxes;
pub(crate) use settings::{StorageKey, register_deployment};
pub(crate) use storage::Storage;
use store::Project;

use crate::Profile;
use crate::three_mf::{self, Limits};
use presentation::{Backfills, Discovery, Embedded};

const CONCURRENT_TRANSFERS: usize = 2;
const CONCURRENT_COVERS: usize = 8;
const STORAGE_TIMEOUT: Duration = Duration::from_secs(180);

#[derive(Clone)]
struct Library {
    pool: PgPool,
    storage: Storage,
    storage_key: Option<StorageKey>,
    storage_roots: Arc<BTreeMap<String, PathBuf>>,
    inboxes: Inboxes,
    slots: Arc<Semaphore>,
    cover_slots: Arc<Semaphore>,
    backfills: Backfills,
    limits: Limits,
}

type Lease = Arc<OwnedSemaphorePermit>;

struct Import {
    import_id: Uuid,
    location_id: Option<Uuid>,
    title: Option<String>,
    source_url: String,
    creator: Option<String>,
    license: Option<String>,
    file_name: String,
    discovery: Option<Discovery>,
}

impl Library {
    fn begin_transfer(&self) -> Result<Lease, ApiError> {
        self.slots
            .clone()
            .try_acquire_owned()
            .map(Arc::new)
            .map_err(|_| {
                ApiError(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "Project transfers are busy. Try again shortly.",
                )
            })
    }
}

pub(crate) fn routes(pool: PgPool, config: &crate::Config) -> Router {
    let limits = Limits::default();
    Router::new()
        .route("/api/projects/library", get(list).post(import))
        .route("/api/projects/inbox", get(inbox::list))
        .route("/api/projects/library/{id}", get(detail))
        .route(
            "/api/projects/library/{id}/move",
            post(moves::move_project).layer(DefaultBodyLimit::max(16 * 1024)),
        )
        .route("/api/projects/library/{id}/cover", get(presentation::cover))
        .route(
            "/api/projects/library/{id}/revisions/{revision_id}/download",
            get(download),
        )
        .route(
            "/api/projects/storage/settings",
            get(settings::get)
                .put(settings::put)
                .layer(DefaultBodyLimit::max(16 * 1024)),
        )
        .method_not_allowed_fallback(|| async {
            ApiError(StatusCode::METHOD_NOT_ALLOWED, "Method not allowed.")
        })
        .layer(DefaultBodyLimit::max(
            limits.archive_bytes as usize + 128 * 1024,
        ))
        .layer(axum::middleware::from_fn(crate::no_store))
        .with_state(Library {
            pool,
            storage: config.storage.clone(),
            storage_key: config.storage_key.clone(),
            storage_roots: Arc::new(config.storage_roots.clone()),
            inboxes: config.inboxes.clone(),
            slots: Arc::new(Semaphore::new(CONCURRENT_TRANSFERS)),
            cover_slots: Arc::new(Semaphore::new(CONCURRENT_COVERS)),
            backfills: Backfills::default(),
            limits,
        })
}

#[derive(Serialize)]
struct List {
    storage_configured: bool,
    projects: Vec<Project>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    inboxes: Vec<String>,
}

async fn list(State(state): State<Library>, profile: Profile) -> Result<Json<List>, ApiError> {
    Ok(Json(List {
        storage_configured: settings::configured(&state).await?,
        projects: store::list(&state.pool, profile.0).await?,
        inboxes: state.inboxes.names(profile),
    }))
}

async fn detail(
    State(state): State<Library>,
    profile: Profile,
    path: Result<Path<Uuid>, PathRejection>,
) -> Result<Json<Project>, ApiError> {
    let Path(id) = path.map_err(|_| ApiError::not_found())?;
    let project = store::get(&state.pool, profile.0, id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    Ok(Json(
        presentation::hydrate(&state, profile.0, project).await,
    ))
}

async fn import(
    State(state): State<Library>,
    profile: Profile,
    headers: HeaderMap,
    multipart: Result<Multipart, MultipartRejection>,
) -> Result<(StatusCode, Json<Project>), upload::Failure> {
    // A cross-origin HTML form can send multipart with the session cookie but
    // cannot set this non-simple header. Projects does not allow CORS.
    if !headers.get_all("X-Prism3D-Upload").iter().eq(["1"]) {
        return Err(ApiError(StatusCode::FORBIDDEN, "Open Projects to upload a 3MF file.").into());
    }
    let lease = state.begin_transfer()?;
    let multipart = multipart.map_err(|_| {
        ApiError(
            StatusCode::BAD_REQUEST,
            "Send the import as multipart form data.",
        )
    })?;
    let (upload, source) = upload::receive(multipart, state.limits).await?;
    let import_id = upload.import_id;
    if let Some(project) = store::replay(&state.pool, profile.0, import_id).await? {
        return Ok((StatusCode::OK, Json(project)));
    }
    // A committed receipt survives removal of the original Inbox file. Only
    // a new attempt needs the source, and no database lock waits on its mount.
    let file = source
        .resolve(&state, profile, &upload.file_name)
        .await
        .map_err(upload::Failure::File)?;
    let mut tx = state.pool.begin().await?;
    let location = match upload.location_id {
        Some(id) => id,
        None => settings::default_id(&mut tx).await?,
    };
    settings::reserve(&mut tx, location).await?;
    let backend = settings::backend(&mut tx, &state, location).await?;
    let limits = state.limits;
    let (staged, embedded) = with_codec(lease.clone(), move || {
        let size = file.metadata().ok().map(|metadata| metadata.len());
        let staged = three_mf::stage(file, limits).map_err(upload::stage_error)?;
        let embedded = Embedded::from_staged(&staged, size);
        Ok((staged, embedded))
    })
    .await
    .map_err(upload::Failure::File)?;
    tokio::time::timeout(STORAGE_TIMEOUT, backend.put(&staged))
        .await
        .map_err(|_| ApiError::storage("time out storing package"))??;
    // Serialize receipt creation only after I/O. The location reservation
    // prevents removal throughout; the current default is irrelevant here.
    settings::lock(&mut tx).await?;
    if let Some(project) = store::replay(&mut *tx, profile.0, import_id).await? {
        tx.rollback().await?;
        return Ok((StatusCode::OK, Json(project)));
    }
    let project = store::insert(
        &mut tx,
        profile.0,
        upload,
        embedded,
        staged.manifest(),
        location,
    )
    .await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(project)))
}

async fn download(
    State(state): State<Library>,
    profile: Profile,
    path: Result<Path<(Uuid, Uuid)>, PathRejection>,
) -> Result<Response, ApiError> {
    let Path((id, revision_id)) = path.map_err(|_| ApiError::not_found())?;
    let lease = state.begin_transfer()?;
    let revision = store::revision(&state.pool, profile.0, id, revision_id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    let bucket = settings::reader(&state, revision.location_id).await?;
    let manifest = revision.manifest.0;
    if !store::manifest_digest(&manifest)
        .is_ok_and(|digest| digest.as_slice() == revision.manifest_sha256)
    {
        return Err(ApiError::storage("verify manifest"));
    }
    let directory = tokio::time::timeout(STORAGE_TIMEOUT, bucket.fetch(&manifest, state.limits))
        .await
        .map_err(|_| ApiError::storage("time out reading package"))??;
    let (file, length) = with_codec(lease.clone(), move || {
        let output = tempfile::tempfile().map_err(|_| ApiError::local("create rebuilt spool"))?;
        let mut file = three_mf::rebuild(&manifest, output, |key| {
            File::open(directory.path().join(key.to_string()))
        })
        .map_err(|_| ApiError::storage("verify and rebuild package"))?;
        let length = file
            .stream_position()
            .map_err(|_| ApiError::local("size rebuilt spool"))?;
        file.seek(SeekFrom::Start(0))
            .map_err(|_| ApiError::local("rewind rebuilt spool"))?;
        Ok((file, length))
    })
    .await?;
    let stream = ReaderStream::new(tokio::fs::File::from_std(file)).map(move |chunk| {
        // Include the lifetime of the open temporary file in the transfer limit.
        let _lease = &lease;
        chunk
    });
    Ok((
        [
            (header::CONTENT_TYPE, HeaderValue::from_static("model/3mf")),
            (header::CONTENT_LENGTH, HeaderValue::from(length)),
            (header::CONTENT_DISPOSITION, attachment(&revision.file_name)),
            (
                header::X_CONTENT_TYPE_OPTIONS,
                HeaderValue::from_static("nosniff"),
            ),
        ],
        Body::from_stream(stream),
    )
        .into_response())
}

async fn with_codec<T: Send + 'static>(
    lease: impl Send + 'static,
    job: impl FnOnce() -> Result<T, ApiError> + Send + 'static,
) -> Result<T, ApiError> {
    tokio::task::spawn_blocking(move || {
        // The blocking task can still be running after a client disconnects.
        let _lease = lease;
        job()
    })
    .await
    .map_err(|_| ApiError::internal("run 3MF codec"))?
}

fn attachment(file_name: &str) -> HeaderValue {
    use std::fmt::Write;
    // Encode every byte except a small ASCII allowlist; nothing user-supplied
    // can escape a parameter or become another HTTP header.
    let mut value = "attachment; filename=\"project.3mf\"; filename*=UTF-8''".to_owned();
    for byte in file_name.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.') {
            value.push(char::from(byte));
        } else {
            let _ = write!(value, "%{byte:02X}");
        }
    }
    HeaderValue::from_str(&value).expect("attachment uses only safe ASCII")
}

fn credential_free_http_url(value: &str) -> Option<Url> {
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

struct ApiError(StatusCode, &'static str);

impl ApiError {
    fn not_found() -> Self {
        Self(StatusCode::NOT_FOUND, "Project or revision not found.")
    }

    fn invalid(message: &'static str) -> Self {
        Self(StatusCode::UNPROCESSABLE_ENTITY, message)
    }

    fn size_limit() -> Self {
        Self(
            StatusCode::PAYLOAD_TOO_LARGE,
            "The upload exceeds the 3MF size or part limit.",
        )
    }

    fn storage(operation: &'static str) -> Self {
        tracing::warn!(operation, "Projects storage unavailable");
        Self(
            StatusCode::SERVICE_UNAVAILABLE,
            "Project storage is unavailable. Check the storage location and try again.",
        )
    }

    fn local(operation: &'static str) -> Self {
        tracing::warn!(operation, "Projects temporary file unavailable");
        Self(
            StatusCode::SERVICE_UNAVAILABLE,
            "Project file processing is unavailable. Check server temporary storage and try again.",
        )
    }

    fn internal(operation: &'static str) -> Self {
        tracing::error!(operation, "Projects Library failed");
        Self(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Could not complete the Library request.",
        )
    }
}

impl From<sqlx::Error> for ApiError {
    fn from(error: sqlx::Error) -> Self {
        tracing::error!(code = ?error.as_database_error().and_then(|e| e.code()), "Projects Library database failed");
        Self(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Could not complete the Library request.",
        )
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        crate::json_error(self.0, self.1)
    }
}
