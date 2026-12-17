mod presentation;
mod settings;
mod storage;
mod store;
mod upload;

use std::fs::File;
use std::io::{Seek, SeekFrom};
use std::sync::Arc;
use std::time::Duration;

use axum::body::Body;
use axum::extract::multipart::MultipartRejection;
use axum::extract::rejection::PathRejection;
use axum::extract::{DefaultBodyLimit, Multipart, Path, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use futures_util::StreamExt;
use serde::Serialize;
use sqlx::PgPool;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use tokio_util::io::ReaderStream;
use url::Url;
use uuid::Uuid;

pub(crate) use settings::StorageKey;
use storage::DestinationId;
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
    slots: Arc<Semaphore>,
    cover_slots: Arc<Semaphore>,
    backfills: Backfills,
    limits: Limits,
}

type Lease = Arc<OwnedSemaphorePermit>;

struct Import {
    import_id: Uuid,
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

    async fn publish_import(
        &self,
        profile: Uuid,
        destination: DestinationId,
        upload: Import,
        embedded: Embedded,
        manifest: &three_mf::Manifest,
    ) -> Result<(StatusCode, Json<Project>), ApiError> {
        let digest =
            store::manifest_digest(manifest).map_err(|_| ApiError::internal("hash manifest"))?;
        let mut tx = self.pool.begin().await?;
        // Settings and imports serialize only at commit, after all S3 I/O.
        let snapshot = settings::lock(&mut tx).await?;
        if let Some(project) = store::replay(&mut *tx, profile, upload.import_id).await? {
            tx.rollback().await?;
            return Ok((StatusCode::OK, Json(project)));
        }
        if snapshot.destination(&self.storage) != Some(destination) {
            return Err(ApiError(
                StatusCode::CONFLICT,
                "Project storage changed during the import. Try the import again.",
            ));
        }
        let project = store::insert(&mut tx, profile, upload, embedded, manifest, digest).await?;
        settings::bind(&mut tx, destination).await?;
        tx.commit().await?;
        Ok((StatusCode::CREATED, Json(project)))
    }
}

pub(crate) fn routes(pool: PgPool, storage: Storage, storage_key: Option<StorageKey>) -> Router {
    let limits = Limits::default();
    Router::new()
        .route("/api/projects/library", get(list).post(import))
        .route("/api/projects/library/{id}", get(detail))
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
            storage,
            storage_key,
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
}

async fn list(State(state): State<Library>, profile: Profile) -> Result<Json<List>, ApiError> {
    Ok(Json(List {
        storage_configured: settings::read(&state.pool).await?.configured(&state),
        projects: store::list(&state.pool, profile.0).await?,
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
) -> Result<(StatusCode, Json<Project>), ApiError> {
    // A cross-origin HTML form can send multipart with the session cookie but
    // cannot set this non-simple header. Projects does not allow CORS.
    if !headers.get_all("X-Prism3D-Upload").iter().eq(["1"]) {
        return Err(ApiError(
            StatusCode::FORBIDDEN,
            "Open Projects to upload a 3MF file.",
        ));
    }
    let lease = state.begin_transfer()?;
    let multipart = multipart.map_err(|_| {
        ApiError(
            StatusCode::BAD_REQUEST,
            "Send the import as multipart form data.",
        )
    })?;
    let (upload, file) = upload::receive(multipart, state.limits).await?;
    let import_id = upload.import_id;
    if let Some(project) = store::replay(&state.pool, profile.0, import_id).await? {
        return Ok((StatusCode::OK, Json(project)));
    }
    let bucket = settings::read(&state.pool).await?.bucket(&state)?;
    let limits = state.limits;
    let (staged, embedded) = with_codec(lease.clone(), move || {
        let size = file.metadata().ok().map(|metadata| metadata.len());
        let staged = three_mf::stage(file, limits).map_err(stage_error)?;
        let embedded = Embedded::from_staged(&staged, size);
        Ok((staged, embedded))
    })
    .await?;
    tokio::time::timeout(STORAGE_TIMEOUT, bucket.put(&staged))
        .await
        .map_err(|_| ApiError::storage("time out storing package"))??;
    state
        .publish_import(profile.0, bucket.id, upload, embedded, staged.manifest())
        .await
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
    let bucket = settings::read(&state.pool).await?.bucket(&state)?;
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

fn stage_error(error: three_mf::Error) -> ApiError {
    use std::io::ErrorKind;
    use three_mf::Error;
    match error {
        Error::Limit(_) => ApiError::size_limit(),
        Error::Io(error)
            if !matches!(
                error.kind(),
                ErrorKind::InvalidData | ErrorKind::UnexpectedEof
            ) =>
        {
            ApiError::local("stage package")
        }
        _ => ApiError::invalid("The file is not a supported 3MF package."),
    }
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
        tracing::warn!(operation, "Projects S3 storage unavailable");
        Self(
            StatusCode::SERVICE_UNAVAILABLE,
            "Project storage is unavailable. Ask the administrator to check S3 and try again.",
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
