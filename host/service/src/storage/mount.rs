//! Release-owned location bootstrap. Local metadata stays outside every managed
//! root. An existing enrollment is never initialized again, even during outages.

use std::collections::BTreeMap;
use std::fs::{DirBuilder, File};
use std::io::{self, ErrorKind};
use std::os::unix::fs::{DirBuilderExt, MetadataExt};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use prism3d_storage::registry::{Installation, LocalRegistry, RegistryError, deployment};
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};

const DIRECTORY: &str = "PRISM3D_STORAGE_DIR";
const ARCHIVE: &str = "PRISM3D_STORAGE_ARCHIVE_DIR";
const S3: &str = "PRISM3D_STORAGE_S3_DIR";
const CATALOG: &str = "catalog.sqlite3";
// Match the managed clip catalog's bounded wait for another writer.
const BUSY_TIMEOUT: Duration = Duration::from_secs(5);

/// One Storage registration. Clones share the catalog, reader leases and lock.
#[derive(Clone)]
pub struct Mount {
    /// The release binds each installed owner to this same registry.
    pub registry: Arc<LocalRegistry>,
    /// Stable Storage identity, including the initial local destination.
    pub installation: Installation,
    _lock: Arc<File>,
}

/// Failure to establish exclusive local custody or open a configured destination.
#[derive(Debug, thiserror::Error)]
pub enum MountError {
    #[error("{DIRECTORY} must name an absolute private local directory")]
    Directory,
    #[error("the archive must be an absolute dedicated directory outside Storage")]
    Archive,
    #[error("cannot prepare and lock the private Storage directory")]
    Custody(#[from] io::Error),
    #[error("could not open the Storage catalog")]
    Catalog(#[from] sqlx::Error),
    #[error("could not migrate the Storage catalog")]
    Migration(#[from] sqlx::migrate::MigrateError),
    #[error("could not verify the Storage destination: {0}")]
    Registry(#[from] RegistryError),
    #[error("invalid deployment limit on managed clips")]
    Quota,
    #[error("cannot load the trusted Storage S3 deployment")]
    Deployment(#[from] deployment::Error),
}

#[derive(Clone, Copy)]
enum Primary {
    Local,
    Clips { quota: Option<u64> },
}

impl Primary {
    fn key(self) -> &'static str {
        match self {
            Self::Local => "local",
            Self::Clips { .. } => "clips",
        }
    }
}

impl Mount {
    /// Use the release's local SQLite volume unless the operator named a
    /// separate directory. Do not silently use ephemeral disk on all-Postgres.
    ///
    /// # Errors
    /// Rejects invalid configuration and failures opening the private catalog.
    pub async fn standalone(
        sqlite: Option<&Path>,
        lookup: impl Fn(&str) -> Option<PathBuf>,
    ) -> Result<Option<Self>, MountError> {
        let archive = lookup(ARCHIVE);
        let slots = lookup(S3);
        let directory = match (lookup(DIRECTORY), sqlite) {
            (Some(path), _) => path,
            (None, Some(file)) => tokio::fs::canonicalize(file)
                .await?
                .with_file_name("prism3d-storage"),
            (None, None) if archive.is_none() && slots.is_none() => return Ok(None),
            (None, None) => return Err(MountError::Directory),
        };
        Self::open(directory, Primary::Local, archive, slots)
            .await
            .map(Some)
    }

    /// Open the pre-provisioned managed clip directory, retaining its root
    /// keys, enrollment and admission ceiling across releases.
    ///
    /// # Errors
    /// Rejects invalid configuration and failures opening the private catalog.
    pub async fn clips(
        directory: PathBuf,
        archive: Option<PathBuf>,
        quota: Option<u64>,
        slots: Option<PathBuf>,
    ) -> Result<Self, MountError> {
        Self::open(directory, Primary::Clips { quota }, archive, slots).await
    }

    async fn open(
        directory: PathBuf,
        primary: Primary,
        archive: Option<PathBuf>,
        slots: Option<PathBuf>,
    ) -> Result<Self, MountError> {
        let key = primary.key();
        let name = match primary {
            Primary::Local => "Local storage",
            Primary::Clips { .. } => "Timelapses",
        };
        let roots = deployment_roots(&directory, key, archive)?;
        let catalog = directory.join(CATALOG);
        let lock = tokio::task::spawn_blocking(move || lock_directory(&directory, primary))
            .await
            .map_err(io::Error::other)??;
        let options = SqliteConnectOptions::new()
            .filename(catalog)
            .create_if_missing(true)
            .busy_timeout(BUSY_TIMEOUT);
        let pool = SqlitePoolOptions::new().connect_with(options).await?;
        let mut registry = LocalRegistry::sqlite(pool, roots).await?;
        if let Primary::Clips { quota: Some(bytes) } = primary {
            registry = registry
                .with_local_quota(key, bytes)
                .map_err(|_invalid| MountError::Quota)?;
        }
        if let Some(slots) = slots {
            registry = registry.with_s3(deployment::load(slots).await?);
        }
        let installation = registry.installation().await?;
        match registry.location(installation.initial).await {
            Ok(_) => (),
            Err(RegistryError::Missing) => {
                registry
                    .initialize_fresh_local(installation.initial, key, name)
                    .await?;
            }
            Err(error) => return Err(error.into()),
        }
        Ok(Self {
            registry: Arc::new(registry),
            installation,
            _lock: Arc::new(lock),
        })
    }
}

fn deployment_roots(
    directory: &Path,
    key: &str,
    archive: Option<PathBuf>,
) -> Result<BTreeMap<String, PathBuf>, MountError> {
    if !dedicated_path(directory) {
        return Err(MountError::Directory);
    }
    let mut roots = BTreeMap::from([(key.into(), directory.join(key))]);
    if let Some(archive) = archive {
        if !dedicated_path(&archive)
            || archive.starts_with(directory)
            || directory.starts_with(&archive)
        {
            return Err(MountError::Archive);
        }
        // Mapping a mount neither creates nor enrolls it.
        roots.insert("archive".into(), archive);
    }
    Ok(roots)
}

fn dedicated_path(path: &Path) -> bool {
    path.is_absolute()
        && path.parent().is_some()
        && !path.components().any(|part| part == Component::ParentDir)
}

fn create_private(path: &Path) -> io::Result<()> {
    match DirBuilder::new().mode(0o700).create(path) {
        Err(error) if error.kind() == ErrorKind::AlreadyExists => Ok(()),
        result => result,
    }
}

fn lock_directory(path: &Path, primary: Primary) -> io::Result<File> {
    if matches!(primary, Primary::Local) {
        // Validate every parent before creating a child; never follow an
        // intermediate symlink or create a missing volume hierarchy.
        prism3d_storage::directory(path.parent().ok_or(ErrorKind::InvalidInput)?)?;
        create_private(path)?;
    }
    let lock = prism3d_storage::directory(path)?;
    if lock.metadata()?.mode() & 0o077 != 0 {
        return Err(ErrorKind::PermissionDenied.into());
    }
    lock.try_lock()?;
    match path.join(CATALOG).symlink_metadata() {
        Ok(meta) if meta.is_file() && meta.nlink() == 1 => (),
        Err(error) if error.kind() == ErrorKind::NotFound => {
            let root = path.join(primary.key());
            if matches!(primary, Primary::Local) {
                create_private(&root)?;
            }
            prism3d_storage::directory(&root)?;
        }
        _ => return Err(ErrorKind::InvalidInput.into()),
    }
    Ok(lock)
}
