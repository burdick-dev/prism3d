//! Composition shared by the bundled and standalone `project-service` binary.

use std::collections::BTreeMap;
use std::env::VarError;
use std::fs::{File, TryLockError};
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use prism3d_contracts::storage::objects_v1::LocationId;
use prism3d_storage::registry::{Installation, LocalRegistry, RegistryError, deployment as s3};
use project_service::{Config, Database, ManagedStorage};
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use uuid::Uuid;

const DEFAULT_ROOT: &str = "Workshop Library";
const LIBRARY_DIR: &str = "library";
const CATALOG: &str = "catalog.sqlite3";
const DATABASE_URL: &str = "PRISM3D_STORAGE_DATABASE_URL";
const DATABASE_TIMEOUT: Duration = Duration::from_secs(5);

enum Catalog {
    Sqlite,
    Postgres(Box<PgConnectOptions>),
}

#[derive(Debug, thiserror::Error)]
pub(super) enum Error {
    #[error("PROJECT_STORAGE_DATA_DIR must name a private local directory")]
    DataDirectory(#[source] io::Error),
    #[error("another Projects process owns the managed Storage data directory")]
    AlreadyRunning,
    #[error("invalid Projects startup configuration: {0}")]
    Projects(String),
    #[error("{DATABASE_URL} must be a PostgreSQL connection URL")]
    CatalogUrl,
    #[error("{DATABASE_URL} must be a PostgreSQL connection URL")]
    ParseCatalogUrl(#[from] url::ParseError),
    #[error("{DATABASE_URL} must be a PostgreSQL connection URL")]
    CatalogOptions(#[source] sqlx::Error),
    #[error("Projects and managed Storage require separate databases")]
    SharedDatabase,
    #[error("could not open the private managed Storage catalog")]
    Catalog(#[from] sqlx::Error),
    #[error("could not migrate the private managed Storage catalog")]
    Migration(#[from] sqlx::migrate::MigrateError),
    #[error("could not initialize the default managed Storage location: {0}")]
    Local(#[from] RegistryError),
    #[error(transparent)]
    S3(#[from] s3::Error),
}

impl Catalog {
    fn select(url: Result<String, VarError>, projects: &Database) -> Result<Self, Error> {
        let url = match url {
            Ok(url) => url,
            Err(VarError::NotPresent) => return Ok(Self::Sqlite),
            Err(VarError::NotUnicode(_)) => return Err(Error::CatalogUrl),
        };
        let options = postgres_options(&url)?;
        if let Database::Postgres(projects) = projects
            && let Ok(projects) = projects.parse::<PgConnectOptions>()
            && postgres_destination(&options) == postgres_destination(&projects)
        {
            return Err(Error::SharedDatabase);
        }
        Ok(Self::Postgres(Box::new(options)))
    }

    async fn registry(
        self,
        directory: &Path,
        roots: BTreeMap<String, PathBuf>,
    ) -> Result<LocalRegistry, Error> {
        match self {
            Self::Sqlite => {
                let options = SqliteConnectOptions::new()
                    .filename(directory.join(CATALOG))
                    .create_if_missing(true)
                    .busy_timeout(DATABASE_TIMEOUT);
                let pool = SqlitePoolOptions::new()
                    .acquire_timeout(DATABASE_TIMEOUT)
                    .connect_with(options)
                    .await?;
                Ok(LocalRegistry::sqlite(pool, roots).await?)
            }
            Self::Postgres(options) => {
                let pool = PgPoolOptions::new()
                    .acquire_timeout(DATABASE_TIMEOUT)
                    .connect_with(*options)
                    .await?;
                Ok(LocalRegistry::postgres(pool, roots).await?)
            }
        }
    }
}

fn postgres_options(url: &str) -> Result<PgConnectOptions, Error> {
    let parsed = url::Url::parse(url)?;
    let host = parsed.host().is_some()
        || parsed
            .query_pairs()
            .any(|(key, value)| key == "host" && !value.is_empty());
    if !host || !matches!(parsed.scheme(), "postgres" | "postgresql") {
        return Err(Error::CatalogUrl);
    }
    url.parse().map_err(Error::CatalogOptions)
}

fn postgres_destination(options: &PgConnectOptions) -> (&str, Option<&Path>, u16, Option<&str>) {
    (
        options.get_host(),
        options.get_socket().map(PathBuf::as_path),
        options.get_port(),
        options.get_database(),
    )
}

pub(super) async fn start(path: &Path, projects: &Database) -> Result<(Config, File), Error> {
    let catalog = Catalog::select(std::env::var(DATABASE_URL), projects)?;
    let slots = std::env::var_os("PROJECT_STORAGE_S3_DIR").map(PathBuf::from);
    configured(path, catalog, slots, |name| std::env::var(name).ok()).await
}

async fn configured(
    path: &Path,
    catalog: Catalog,
    slots: Option<PathBuf>,
    lookup: impl Fn(&str) -> Option<String>,
) -> Result<(Config, File), Error> {
    let root = path.join(LIBRARY_DIR);
    let config = Config::from_lookup_with_default_root(lookup, DEFAULT_ROOT, root)
        .map_err(Error::Projects)?;
    let deployment = match slots {
        Some(dir) => Some(s3::load(dir).await?),
        None => None,
    };
    let (mut registry, lineage, initial, lock) =
        open(path, catalog, config.storage_roots().clone()).await?;
    if let Some(deployment) = deployment {
        registry = registry.with_s3(deployment);
    }
    let managed = ManagedStorage::from_registry(lineage, Arc::new(registry), initial);
    Ok((config.with_managed_storage(managed), lock))
}

async fn open(
    directory: &Path,
    catalog: Catalog,
    roots: BTreeMap<String, PathBuf>,
) -> Result<(LocalRegistry, Uuid, LocationId, File), Error> {
    let catalog_dir = directory.to_path_buf();
    let lock = tokio::task::spawn_blocking(move || lock_directory(&catalog_dir))
        .await
        .map_err(|error| Error::DataDirectory(io::Error::other(error)))??;
    let registry = catalog.registry(directory, roots).await?;
    let Installation { lineage, initial } = registry.installation().await?;
    // On restart do not make an offline default root gate Discover or other
    // locations. Storage verifies the saved marker before each use of it.
    match registry.location(initial).await {
        Ok(_) => (),
        Err(RegistryError::Missing) => {
            registry
                .initialize_fresh_local(initial, DEFAULT_ROOT, DEFAULT_ROOT)
                .await?;
        }
        Err(error) => return Err(error.into()),
    }
    Ok((registry, lineage, initial, lock))
}

fn lock_directory(path: &Path) -> Result<File, Error> {
    let directory = prism3d_storage::directory(path).map_err(Error::DataDirectory)?;
    let metadata = directory.metadata().map_err(Error::DataDirectory)?;
    if metadata.permissions().mode() & 0o077 != 0 {
        return Err(Error::DataDirectory(io::ErrorKind::PermissionDenied.into()));
    }
    // This release only supports a local disk. The lock excludes overlapping
    // owners for the full process lifetime without relying on container names.
    match directory.try_lock() {
        Ok(()) => Ok(directory),
        Err(TryLockError::WouldBlock) => Err(Error::AlreadyRunning),
        Err(TryLockError::Error(error)) => Err(Error::DataDirectory(error)),
    }
}

#[cfg(test)]
mod tests;
