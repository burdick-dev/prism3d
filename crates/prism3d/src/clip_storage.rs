//! The current split-process package can host Storage in the Workshop
//! executable only when Projects (and its registry) is absent.

use std::{env, fs::File, path::PathBuf, sync::Arc};

use printer_service::ClipStorage;
use prism3d_host::WorkshopProfile;

use super::{RunError, machines_database};

const DIRECTORY: &str = "PRISM3D_CLIP_STORAGE_DIR";

pub(super) struct Mount {
    pub storage: Arc<ClipStorage>,
    // Held through server shutdown, or the entire offline conversion.
    _lock: File,
}

#[derive(Debug, thiserror::Error)]
pub(super) enum Error {
    #[error("managed clips require an absolute {DIRECTORY} and PROJECTS_PROFILE=without_projects")]
    Configuration,
    #[error("cannot lock a private local Storage directory")]
    Directory(#[source] std::io::Error),
    #[error("could not open the clip Storage catalog")]
    Catalog(#[from] sqlx::Error),
    #[error("could not migrate the clip Storage catalog")]
    Migration(#[from] sqlx::migrate::MigrateError),
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[error("could not verify the clip Storage destination: {0}")]
    Registry(#[from] prism3d_storage::registry::RegistryError),
    #[error(transparent)]
    Transition(#[from] printer_service::ClipStorageError),
}

pub(super) async fn migrate() -> Result<(), RunError> {
    let mount = open(WorkshopProfile::configured(false))
        .await?
        .ok_or(Error::Configuration)?;
    let machines = machines_database::Config::from_env()?.prepare().await?;
    let count = mount
        .storage
        .migrate_inline(&machines)
        .await
        .map_err(Error::from)?;
    tracing::info!(count, "migrated retained timelapses");
    Ok(())
}

pub(super) async fn open(profile: WorkshopProfile) -> Result<Option<Mount>, Error> {
    let Some(path) = env::var_os(DIRECTORY) else {
        return Ok(None);
    };
    configured(profile, path.into()).await.map(Some)
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
async fn configured(_: WorkshopProfile, _: PathBuf) -> Result<Mount, Error> {
    Err(Error::Configuration)
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
async fn configured(profile: WorkshopProfile, directory: PathBuf) -> Result<Mount, Error> {
    use std::time::Duration;

    use prism3d_storage::registry::{LocalRegistry, RegistryError};
    use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};

    if !matches!(profile, WorkshopProfile::WithoutProjects) || !directory.is_absolute() {
        return Err(Error::Configuration);
    }
    let (directory, lock) = tokio::task::spawn_blocking(move || lock_directory(directory))
        .await
        .map_err(|error| Error::Directory(std::io::Error::other(error)))?
        .map_err(Error::Directory)?;
    let options = SqliteConnectOptions::new()
        .filename(directory.join("catalog.sqlite3"))
        .create_if_missing(true)
        .busy_timeout(Duration::from_secs(5));
    let pool = SqlitePoolOptions::new().connect_with(options).await?;
    let roots = [("clips".into(), directory.join("clips"))].into();
    let registry = Arc::new(LocalRegistry::sqlite(pool, roots).await?);
    let installation = registry.installation().await?;
    // Never initialize a missing/replaced root on restart. Existing bindings
    // are verified at use so an offline disk doesn't stop machine control.
    match registry.location(installation.initial).await {
        Ok(_) => (),
        Err(RegistryError::Missing) => {
            registry
                .initialize_fresh_local(installation.initial, "clips", "Timelapses")
                .await?;
        }
        Err(error) => return Err(error.into()),
    }
    let storage = ClipStorage::new(installation.lineage, installation.initial, |access| {
        Arc::new(registry.owned_objects(access))
    });
    Ok(Mount {
        storage: Arc::new(storage),
        _lock: lock,
    })
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn lock_directory(directory: PathBuf) -> std::io::Result<(PathBuf, File)> {
    use std::os::unix::fs::MetadataExt;

    let lock = prism3d_storage::directory(&directory)?;
    if lock.metadata()?.mode() & 0o077 != 0 {
        return Err(std::io::ErrorKind::PermissionDenied.into());
    }
    lock.try_lock()?;
    match directory.join("catalog.sqlite3").symlink_metadata() {
        Ok(meta) if meta.is_file() && meta.nlink() == 1 => (),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            prism3d_storage::directory(&directory.join("clips"))?;
        }
        _ => return Err(std::io::ErrorKind::InvalidInput.into()),
    }
    Ok((directory, lock))
}
