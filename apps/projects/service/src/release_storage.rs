//! Composition shared by the bundled and standalone `project-service` binary.

mod s3;

use std::collections::BTreeMap;
use std::fs::{File, TryLockError};
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use prism3d_contracts::storage::objects_v1::LocationId;
use prism3d_storage::registry::{LocalRegistry, RegistryError};
use project_service::{Config, ManagedStorage};
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use uuid::Uuid;

const DEFAULT_ROOT: &str = "Workshop Library";
const LIBRARY_DIR: &str = "library";
const CATALOG: &str = "catalog.sqlite3";
const DATABASE_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Debug, thiserror::Error)]
pub(super) enum Error {
    #[error("PROJECT_STORAGE_DATA_DIR must name a private local directory")]
    DataDirectory(#[source] io::Error),
    #[error("another Projects process owns the managed Storage data directory")]
    AlreadyRunning,
    #[error("invalid Projects startup configuration: {0}")]
    Projects(String),
    #[error("could not open the private managed Storage catalog")]
    Catalog(#[from] sqlx::Error),
    #[error("could not migrate the private managed Storage catalog")]
    Migration(#[from] sqlx::migrate::MigrateError),
    #[error("could not initialize the default managed Storage location: {0}")]
    Local(#[from] RegistryError),
    #[error(transparent)]
    S3(#[from] s3::Error),
}

pub(super) async fn start() -> Result<(Config, File), Error> {
    let path = PathBuf::from(std::env::var_os("PROJECT_STORAGE_DATA_DIR").unwrap_or_default());
    let slots = std::env::var_os("PROJECT_STORAGE_S3_DIR").map(PathBuf::from);
    configured(&path, slots, |name| std::env::var(name).ok()).await
}

async fn configured(
    path: &Path,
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
    let (mut registry, lineage, initial, lock) = open(path, config.storage_roots().clone()).await?;
    if let Some(deployment) = deployment {
        registry = registry.with_s3(deployment);
    }
    let managed = ManagedStorage::from_registry(lineage, Arc::new(registry), initial);
    Ok((config.with_managed_storage(managed), lock))
}

async fn open(
    directory: &Path,
    roots: BTreeMap<String, PathBuf>,
) -> Result<(LocalRegistry, Uuid, LocationId, File), Error> {
    let catalog_dir = directory.to_path_buf();
    let lock = tokio::task::spawn_blocking(move || lock_directory(&catalog_dir))
        .await
        .map_err(|error| Error::DataDirectory(io::Error::other(error)))??;
    let options = SqliteConnectOptions::new()
        .filename(directory.join(CATALOG))
        .create_if_missing(true)
        .busy_timeout(DATABASE_TIMEOUT);
    let pool = SqlitePoolOptions::new()
        .acquire_timeout(DATABASE_TIMEOUT)
        .connect_with(options)
        .await?;
    let registry = LocalRegistry::sqlite(pool.clone(), roots).await?;
    let (lineage, initial) = installation(&pool).await?;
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

async fn installation(pool: &sqlx::SqlitePool) -> Result<(Uuid, LocationId), sqlx::Error> {
    // Keep both IDs in this catalog, so replacing it cannot silently rebind an
    // existing Projects database, even if the configured paths are identical.
    sqlx::query(
        "create table if not exists release_installation (
            singleton integer primary key check (singleton = 1),
            lineage blob not null,
            initial_location blob not null
        )",
    )
    .execute(pool)
    .await?;
    sqlx::query(
        "insert into release_installation (singleton, lineage, initial_location)
         values (1, ?, ?) on conflict (singleton) do nothing",
    )
    .bind(Uuid::new_v4())
    .bind(Uuid::new_v4())
    .execute(pool)
    .await?;
    let (lineage, initial): (Uuid, Uuid) =
        sqlx::query_as("select lineage, initial_location from release_installation")
            .fetch_one(pool)
            .await?;
    Ok((lineage, initial.into()))
}

#[cfg(test)]
mod tests;
