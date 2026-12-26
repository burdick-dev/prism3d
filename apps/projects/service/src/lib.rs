//! Project service startup and routing.

mod community;
mod config;
mod database;
mod description;
mod designs;
mod discover;
mod library;
pub mod retention;
#[cfg(test)]
mod test_database;
pub mod three_mf;
mod vault;

use std::net::SocketAddr;
use std::sync::Arc;

use axum::extract::rejection::PathRejection;
use axum::extract::{FromRequestParts, Path, Request, State};
use axum::http::request::Parts;
use axum::http::{HeaderValue, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use prism3d_contracts::host::identity_v1::Identity;
use prism3d_contracts::projects::protected_input_v1::{ProjectsAccess, ProjectsHistory};
use tokio::net::TcpListener;
use tower::ServiceExt;
use tower_http::services::ServeDir;
use tower_http::services::ServeFile;
use uuid::Uuid;

pub use config::Config;
pub use database::{Database, Engine, Pool};
pub use library::{
    Cleanup, LooseInput, ManagedStorage, ManagedStorageBindError, PROJECTS_OWNER, accounting,
};
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub use library::{ProjectTierOutcome, ProjectTierStatus, ProjectTierStep, ProjectTiering};

const MAX_IMPORT_TEXT_BYTES: usize = 4096;

/// Why Projects could not start.
#[derive(Debug, thiserror::Error)]
pub enum StartError {
    #[error("database connection failed: {0}")]
    Connect(#[source] sqlx::Error),
    #[error("could not verify the Projects database: {0}")]
    VerifyDatabase(#[source] sqlx::Error),
    #[error("Projects requires a dedicated database (the public schema on PostgreSQL)")]
    SharedDatabase,
    #[error("Projects requires a local SQLite database with WAL enabled")]
    JournalMode,
    #[error("database migration failed: {0}")]
    Migrate(#[source] sqlx::migrate::MigrateError),
    #[error("could not register Projects storage locations: {0}")]
    Register(#[source] sqlx::Error),
    #[error("could not bind managed Projects storage: {0}")]
    ManagedStorage(#[from] ManagedStorageBindError),
    #[error("could not create web search client: {0}")]
    WebSearch(#[source] reqwest::Error),
    #[error("bind failed: {0}")]
    Bind(#[source] std::io::Error),
}

/// Connects and migrates before binding a socket. Projects does not need the
/// workshop's tables or any other service in order to start.
pub async fn start(
    database_url: &str,
    bind: SocketAddr,
) -> Result<(TcpListener, Router), StartError> {
    start_configured(database_url, bind, Config::default()).await
}

pub async fn start_configured(
    database_url: &str,
    bind: SocketAddr,
    config: Config,
) -> Result<(TcpListener, Router), StartError> {
    let (listener, router, _) = start_with_staging(database_url, bind, config).await?;
    Ok((listener, router))
}

/// Keep production operations off the HTTP listener, even behind the proxy.
pub struct Staging {
    router: Router,
    library: library::Library,
    /// Run once in the background for as long as the service is up.
    pub cleanup: Cleanup,
}

impl Staging {
    /// Private Projects operations. The release supplies an authenticated
    /// profile for each interactive call, never a Storage administration role.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[must_use]
    pub fn tiering(&self) -> Option<ProjectTiering> {
        ProjectTiering::new(self.library.clone())
    }

    /// Bind v1 preparation to the registered workflow and the Projects
    /// audience of Host Identity. The release supplies externally verified
    /// Projects history; it must not bind against an unreconciled restore.
    #[must_use]
    pub fn loose_input(
        &self,
        access: ProjectsAccess,
        identity: Arc<dyn Identity>,
        history: ProjectsHistory,
    ) -> LooseInput {
        LooseInput::new(self.library.clone(), access, identity, history)
    }
}

#[cfg(unix)]
impl Staging {
    /// The directory is the trust boundary. Only Projects may write it.
    pub async fn bind(
        self,
        directory: &std::path::Path,
    ) -> std::io::Result<(tokio::net::UnixListener, Router)> {
        use std::io::{Error, ErrorKind};
        use std::os::unix::fs::{FileTypeExt, PermissionsExt};
        use tokio::{
            fs,
            net::{UnixListener, UnixStream},
        };

        let metadata = fs::symlink_metadata(directory).await?;
        if !directory.is_absolute()
            || !metadata.is_dir()
            || metadata.permissions().mode() & 0o077 != 0
        {
            return Err(Error::new(
                ErrorKind::PermissionDenied,
                "expected a private staging directory",
            ));
        }
        let path = directory.join("staging.sock");
        // A restart can leave a socket in a volume still mounted by Prism3D.
        // Never unlink an active listener or a non-socket file.
        if let Ok(entry) = fs::symlink_metadata(&path).await
            && entry.file_type().is_socket()
            && UnixStream::connect(&path)
                .await
                .is_err_and(|e| e.kind() == ErrorKind::ConnectionRefused)
        {
            fs::remove_file(&path).await?;
        }
        Ok((UnixListener::bind(path)?, self.router))
    }
}

pub async fn start_with_staging(
    database_url: &str,
    bind: SocketAddr,
    config: Config,
) -> Result<(TcpListener, Router, Staging), StartError> {
    start_database(&Database::Postgres(database_url.to_owned()), bind, config).await
}

/// Apply the selected Projects history and bind the service to its trusted network boundary.
pub async fn start_database(
    database: &Database,
    bind: SocketAddr,
    config: Config,
) -> Result<(TcpListener, Router, Staging), StartError> {
    let pool = Pool::connect(database).await?;
    ManagedStorage::bind(&pool, config.managed_storage.as_ref()).await?;
    tracing::info!(engine = ?pool.engine(), "Projects database ready");
    if config.managed_storage.is_none() {
        library::register_deployment(&pool, &config.storage)
            .await
            .map_err(StartError::Register)?;
    }

    let mut router = Router::new()
        .route("/health", get(|| async { "ok" }))
        .route("/api/projects/health", get(project_health));
    if let Some(root) = &config.web_root {
        let index = ServeFile::new(root.join("index.html"));
        // Keep existing /projects bookmarks on the same pages. The build's
        // asset URLs and the API remain namespaced independently of page links.
        let pages = Router::new()
            .route_service("/workspace", index.clone())
            .route_service("/workspace/", index.clone())
            .route_service("/workspace/uploads", index.clone())
            .route(
                "/workspace/uploads/{id}",
                get(project_page).with_state(index.clone()),
            )
            .route_service("/library", index.clone())
            .route_service("/library/", index.clone())
            .route_service("/library/discover", index.clone())
            .route_service("/library/import", index.clone())
            .route("/library/{id}", get(project_page).with_state(index.clone()));
        let documents = pages
            .clone()
            .nest("/projects", pages)
            .route_service("/projects", index.clone())
            .route_service("/projects/", index.clone())
            .route_service("/projects/discover", index)
            .layer(tower_http::set_header::SetResponseHeaderLayer::overriding(
                axum::http::HeaderName::from_static("x-prism3d-document"),
                axum::http::HeaderValue::from_static("projects"),
            ));
        router = router
            .merge(documents)
            .nest_service("/projects/assets", ServeDir::new(root.join("assets")));
    }
    let mut config = config;
    let local = library::Library::new(pool.clone(), &config);
    let (library, private, cleanup) = library::routes(local.clone());
    let staging = Staging {
        router: private,
        library: local,
        cleanup,
    };
    let router = router
        .merge(designs::routes(pool.clone()))
        .merge(library)
        .merge(community::routes(pool.clone(), config.community.take()))
        .merge(discover::routes(pool, config).map_err(StartError::WebSearch)?);
    let listener = TcpListener::bind(bind).await.map_err(StartError::Bind)?;
    Ok((listener, router, staging))
}

async fn project_page(
    State(index): State<ServeFile>,
    path: Result<Path<Uuid>, PathRejection>,
    request: Request,
) -> Response {
    if path.is_err() {
        return StatusCode::NOT_FOUND.into_response();
    }
    match index.oneshot(request).await {
        Ok(response) => response.into_response(),
        Err(never) => match never {},
    }
}

async fn project_health(_: Profile) -> &'static str {
    "ok"
}

/// The private listener is reachable through the trusted proxy. It receives
/// the profile from the session check, never the browser's cookie or header.
#[derive(Clone, Copy)]
struct Profile(Uuid);

impl<S: Send + Sync> FromRequestParts<S> for Profile {
    type Rejection = Unauthorized;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Self::Rejection> {
        let mut profiles = parts.headers.get_all("X-Prism3D-Profile").iter();
        let profile = profiles
            .next()
            .and_then(|value| value.to_str().ok())
            .and_then(|value| Uuid::parse_str(value).ok())
            .ok_or(Unauthorized)?;
        if profiles.next().is_some() {
            return Err(Unauthorized);
        }
        Ok(Self(profile))
    }
}

struct Unauthorized;

impl IntoResponse for Unauthorized {
    fn into_response(self) -> Response {
        json_error(StatusCode::UNAUTHORIZED, "Sign in to use Projects.")
    }
}

fn json_error(status: StatusCode, error: &'static str) -> Response {
    (status, Json(serde_json::json!({ "error": error }))).into_response()
}

async fn no_store(request: Request, next: Next) -> Response {
    let mut response = next.run(request).await;
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
    response
}
