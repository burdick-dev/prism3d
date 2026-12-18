mod destination;
#[cfg(any(target_os = "linux", target_os = "macos"))]
mod filesystem;
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(super) mod read_only;
mod s3;
#[cfg(all(test, any(target_os = "linux", target_os = "macos")))]
mod tests;

use std::path::Path;

use tempfile::TempDir;
use uuid::Uuid;

use super::ApiError;
use crate::three_mf::{BlobKey, Limits, Manifest, StagedPackage};
pub(super) use destination::{Destination, DestinationId};
pub(crate) use s3::{Bucket, Storage};

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(super) async fn with_worker<T: Send + 'static>(
    permit: tokio::sync::SemaphorePermit<'static>,
    operation: &'static str,
    job: impl FnOnce() -> T + Send + 'static,
) -> Result<T, ApiError> {
    tokio::task::spawn_blocking(move || {
        // A timed-out request cannot cancel a worker stuck on a mounted drive.
        let _permit = permit;
        job()
    })
    .await
    .map_err(|_| ApiError::internal(operation))
}

#[derive(Clone)]
pub(in crate::library) enum Backend {
    S3(Bucket),
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    Filesystem(filesystem::Filesystem),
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
        }
    }

    pub(in crate::library) async fn put(&self, staged: &StagedPackage) -> Result<(), ApiError> {
        match self {
            Self::S3(bucket) => bucket.put(staged).await,
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            Self::Filesystem(fs) => {
                fs.put(staged.blobs().map(|(key, path)| (key, path.to_owned())))
                    .await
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
        }
    }

    pub(in crate::library) async fn fetch(
        &self,
        manifest: &Manifest,
        limits: Limits,
    ) -> Result<TempDir, ApiError> {
        match self {
            Self::S3(bucket) => bucket.fetch(manifest, limits).await,
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            Self::Filesystem(fs) => fs.fetch(manifest, limits).await,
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
        }
    }
}

// Gzip may be slightly bigger than incompressible input. Bound the aggregate
// spool independently of both manifest and storage metadata.
fn spool_limit(limits: Limits) -> u64 {
    limits.expanded_bytes + limits.expanded_bytes / 16 + 1024 * limits.entries as u64
}
