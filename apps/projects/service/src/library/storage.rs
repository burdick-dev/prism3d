mod destination;
#[cfg(any(target_os = "linux", target_os = "macos"))]
mod filesystem;
mod inventory;
mod managed;
mod publication;
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(super) mod read_only {
    pub(in crate::library) use prism3d_storage::{directory, regular_file};
    pub(super) use prism3d_storage::{directory_flags, is_single_file};

    pub(in crate::library) const MARKER: &str = ".prism3d-projects";
}
mod s3;
#[cfg(all(test, any(target_os = "linux", target_os = "macos")))]
mod tests;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use tempfile::TempDir;
use uuid::Uuid;

use super::ApiError;
use crate::three_mf::{BlobKey, Limits, Manifest, StagedPackage};
pub(super) use destination::{Destination, DestinationId};
pub(super) use inventory::{Observed, eligible_working_path};
pub(super) use managed::BoundLocation;
pub(super) use publication::{MANIFEST_LIMIT, portable_character};
pub(crate) use s3::{Bucket, Storage};

/// Only service-created fetch directories and fixed-width, hex-encoded keys
/// can name a download spool entry. Never accept a path from the caller.
pub(super) fn open_fetched(spool: &TempDir, key: BlobKey) -> std::io::Result<std::fs::File> {
    let entry = spool.as_ref().join(key.to_string());
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    return filesystem::open_spooled(&entry);
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    std::fs::File::open(entry)
}

async fn blocking<T: Send + 'static>(
    operation: &'static str,
    job: impl FnOnce() -> std::io::Result<T> + Send + 'static,
) -> Result<T, ApiError> {
    static WORKERS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(16);
    run(&WORKERS, operation, job).await
}

async fn run<T: Send + 'static>(
    workers: &'static tokio::sync::Semaphore,
    operation: &'static str,
    job: impl FnOnce() -> std::io::Result<T> + Send + 'static,
) -> Result<T, ApiError> {
    let permit = workers
        .try_acquire()
        .map_err(|_no_permits| ApiError::storage(operation))?;
    super::worker::run(permit, operation, job)
        .await?
        .map_err(ApiError::storage_cause(operation))
}

#[derive(Clone)]
pub(in crate::library) enum Backend {
    S3(Bucket),
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    Filesystem(filesystem::Filesystem),
    Managed(BoundLocation),
}

impl Backend {
    /// Only for registration. Keep this ID separate from the location ID so
    /// removing and adding the same root never revives an old location binding.
    pub(in crate::library) async fn filesystem_id(root: &Path) -> Result<Uuid, ApiError> {
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        return filesystem::Filesystem::id(root).await;
        #[cfg(not(any(target_os = "linux", target_os = "macos")))]
        {
            let _ = root;
            Err(ApiError::storage("unsupported filesystem platform"))
        }
    }

    pub(in crate::library) async fn filesystem(
        root: &Path,
        id: Uuid,
        initialize: bool,
    ) -> Result<Self, ApiError> {
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        return filesystem::Filesystem::open(root, id, initialize)
            .await
            .map(Self::Filesystem);
        #[cfg(not(any(target_os = "linux", target_os = "macos")))]
        {
            let _ = (root, id, initialize);
            Err(ApiError::storage("unsupported filesystem platform"))
        }
    }

    pub(in crate::library) async fn available(&self) -> bool {
        match self {
            Self::S3(bucket) => bucket.head().await,
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            Self::Filesystem(fs) => fs.available().await,
            Self::Managed(storage) => storage.check().await.is_ok(),
        }
    }

    pub(super) async fn confirm_binding(&self) -> Result<(), ApiError> {
        if let Self::Managed(storage) = self {
            tokio::time::timeout(super::settings::PROBE_TIMEOUT, storage.check())
                .await
                .map_err(ApiError::storage_cause(
                    "time out checking the bound location",
                ))??;
        }
        Ok(())
    }

    /// Return only blobs that still require verification before publication.
    /// The filesystem verifies existing parts during the write itself.
    pub(in crate::library) async fn put(
        &self,
        staged: &StagedPackage,
    ) -> Result<BTreeSet<BlobKey>, ApiError> {
        match self {
            Self::S3(bucket) => bucket.put(staged).await,
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            Self::Filesystem(fs) => {
                fs.put(staged.blobs().map(|(key, path)| (key, path.to_owned())))
                    .await?;
                Ok(BTreeSet::new())
            }
            Self::Managed(storage) => {
                let paths: std::collections::BTreeMap<_, _> = staged.blobs().collect();
                storage
                    .put_parts(staged.manifest(), |key| {
                        paths
                            .get(&key)
                            .map(|path| path.to_path_buf())
                            .ok_or_else(|| ApiError::local("locate staged part"))
                    })
                    .await?;
                Ok(BTreeSet::new())
            }
        }
    }

    /// The directory is the service's private fetch spool, already verified
    /// against this manifest by the move operation, never a configured root.
    pub(in crate::library) async fn put_parts(
        &self,
        manifest: &Manifest,
        directory: &Path,
    ) -> Result<(), ApiError> {
        let files = manifest
            .blob_keys()
            .map(|key| (key, directory.join(key.to_string())));
        match self {
            Self::S3(bucket) => bucket.put_parts(files).await,
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            Self::Filesystem(fs) => fs.put(files).await,
            Self::Managed(storage) => {
                storage
                    .put_parts(manifest, |key| Ok(directory.join(key.to_string())))
                    .await
            }
        }
    }

    pub(in crate::library) async fn fetch(
        &self,
        manifest: &Manifest,
        limits: Limits,
    ) -> Result<TempDir, ApiError> {
        self.fetch_blobs(manifest.blob_keys(), spool_limit(limits))
            .await
    }

    pub(super) async fn fetch_blobs(
        &self,
        keys: impl Iterator<Item = BlobKey>,
        maximum: u64,
    ) -> Result<TempDir, ApiError> {
        match self {
            Self::S3(bucket) => bucket.fetch(keys, maximum).await,
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            Self::Filesystem(fs) => fs.fetch(keys, maximum).await,
            Self::Managed(storage) => storage.fetch(keys, maximum).await,
        }
    }

    /// The filesystem checks any existing file locally. For an S3 conflict
    /// the caller must verify the existing object's contents before reuse.
    pub(super) async fn put_original(
        &self,
        key: BlobKey,
        path: PathBuf,
        size: u64,
    ) -> Result<bool, ApiError> {
        #[cfg(not(any(target_os = "linux", target_os = "macos")))]
        let _ = size;
        match self {
            Self::S3(bucket) => bucket.put_spooled(key, path).await,
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            Self::Filesystem(fs) => {
                fs.put_original(key, path, size).await?;
                Ok(true)
            }
            Self::Managed(storage) => {
                storage.put_gzip(key, size, path).await?;
                Ok(true)
            }
        }
    }

    /// The caller must have established that nothing uses these blobs and that
    /// no writer is active. A blob that is already gone is not an error.
    pub(in crate::library) async fn delete(&self, keys: BTreeSet<BlobKey>) -> Result<(), ApiError> {
        match self {
            Self::S3(bucket) => bucket.delete(keys).await,
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            Self::Filesystem(fs) => fs.delete(keys).await,
            Self::Managed(_) => Err(ApiError::storage("reconcile managed Library release")),
        }
    }

    pub(in crate::library) async fn read_small_part(
        &self,
        key: BlobKey,
        maximum: u64,
    ) -> Result<Option<Vec<u8>>, ApiError> {
        match self {
            Self::S3(bucket) => bucket.read_small_part(key, maximum).await,
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            Self::Filesystem(fs) => fs.read_small_part(key, maximum).await,
            Self::Managed(storage) => storage.small(key, maximum).await,
        }
    }

    pub(in crate::library) async fn read_part_prefix(
        &self,
        key: BlobKey,
        maximum: u64,
    ) -> Result<Vec<u8>, ApiError> {
        if maximum == 0 {
            return Ok(Vec::new());
        }
        match self {
            Self::S3(bucket) => bucket.read_part_prefix(key, maximum).await,
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            Self::Filesystem(fs) => fs.read_part_prefix(key, maximum).await,
            Self::Managed(storage) => storage.prefix(key, maximum).await,
        }
    }
}

// Gzip may be slightly bigger than incompressible input. Bound the aggregate
// spool independently of both manifest and storage metadata.
fn spool_limit(limits: Limits) -> u64 {
    compressed_limit(limits.expanded_bytes, limits.entries)
}

pub(super) fn compressed_limit(bytes: u64, entries: usize) -> u64 {
    bytes + bytes / 16 + 1024 * entries as u64
}
