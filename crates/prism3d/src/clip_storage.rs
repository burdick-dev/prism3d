//! The current split-process package can host Storage in the Workshop
//! executable only when Projects (and its registry) is absent.

use std::{env, path::PathBuf, sync::Arc};

use printer_service::ClipStorage;
use prism3d_host::WorkshopProfile;

use super::{RunError, machines_database};

const DIRECTORY: &str = "PRISM3D_CLIP_STORAGE_DIR";
const ARCHIVE: &str = "PRISM3D_CLIP_ARCHIVE_DIR";
const QUOTA: &str = "PRISM3D_CLIP_QUOTA_BYTES";

pub(super) struct Mount {
    pub storage: Arc<ClipStorage>,
    // Share the catalog and hold its lock through server shutdown or conversion.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    mount: prism3d_host::storage::Mount,
}

#[derive(Debug, thiserror::Error)]
pub(super) enum Error {
    #[error("managed clips require an absolute {DIRECTORY} and PROJECTS_PROFILE=without_projects")]
    Configuration,
    #[error("{QUOTA} must be a nonnegative byte count within the Storage accounting range")]
    Quota,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[error(transparent)]
    Storage(#[from] prism3d_host::storage::MountError),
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
        if env::var_os(ARCHIVE).is_some() || env::var_os(QUOTA).is_some() {
            return Err(Error::Configuration);
        }
        return Ok(None);
    };
    configured(profile, path.into()).await.map(Some)
}

/// Keep the directory lock until the last placement report has finished.
pub(super) async fn supervise(
    mount: Option<Mount>,
    pool: printer_service::database::Pool,
    serving: impl Future<Output = Result<(), String>>,
) -> Result<(), String> {
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    if let Some(mount) = mount {
        let (stop, signal) = tokio::sync::oneshot::channel();
        let (result, ()) = tokio::join!(
            async {
                let result = serving.await;
                drop(stop);
                result
            },
            Box::pin(mount.storage.run_clip_tiering(&pool, signal))
        );
        return result;
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    drop((mount, pool));
    serving.await
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
async fn configured(_: WorkshopProfile, _: PathBuf) -> Result<Mount, Error> {
    Err(Error::Configuration)
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
async fn configured(profile: WorkshopProfile, directory: PathBuf) -> Result<Mount, Error> {
    if !matches!(profile, WorkshopProfile::WithoutProjects) || !directory.is_absolute() {
        return Err(Error::Configuration);
    }
    let quota = env::var_os(QUOTA)
        .map(|value| {
            value
                .to_str()
                .and_then(|s| s.parse::<u64>().ok())
                .ok_or(Error::Quota)
        })
        .transpose()?;
    let mount = prism3d_host::storage::Mount::clips(
        directory,
        env::var_os(ARCHIVE).map(PathBuf::from),
        quota,
        env::var_os("PRISM3D_STORAGE_S3_DIR").map(PathBuf::from),
    )
    .await?;
    let storage = ClipStorage::from_registry(mount.installation, &mount.registry);
    Ok(Mount {
        storage: Arc::new(storage),
        mount,
    })
}

/// The Projects process owns Storage whenever it is installed. Without it,
/// Settings can administer a registry without opting Machines into managed clips.
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(super) async fn settings(
    profile: WorkshopProfile,
    clips: Option<&Mount>,
    identity: Arc<prism3d_host::LocalIdentity>,
    sqlite: Option<&sqlx::SqlitePool>,
) -> Result<axum::Router, Error> {
    if !matches!(profile, WorkshopProfile::WithoutProjects) {
        return Ok(axum::Router::new());
    }
    let mount = match clips {
        Some(clips) => Some(clips.mount.clone()),
        None => {
            let options = sqlite.map(sqlx::SqlitePool::connect_options);
            let file = options.as_ref().map(|db| db.get_filename());
            prism3d_host::storage::Mount::standalone(file, |key| {
                env::var_os(key).map(PathBuf::from)
            })
            .await?
        }
    };
    Ok(prism3d_host::storage::local_routes(identity, mount))
}
