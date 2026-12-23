use std::fs::File;
use std::future::Future;

use prism3d_contracts::storage::objects_v1::StorageError;
use tokio::io::AsyncWrite;

use crate::s3::workspace::validator;

use super::super::buckets::RemoteBucket;

pub use crate::s3::workspace::{RemoteEntry, RemoteManifest};

const ROOT: &str = "Projects/";
const MANIFEST: &str = "project.json";
const KEY_BYTES: usize = 1024; // S3 counts UTF-8 bytes, not Unicode characters.
// Working manifests are small control objects, never an unbounded object buffer.
const MANIFEST_BYTES: u64 = 4 * 1024 * 1024;

/// Native workspace capability for one enrolled bucket, not an object or admin port.
pub struct RemoteWorkspace(RemoteBucket);

impl RemoteWorkspace {
    pub(super) fn new(bucket: RemoteBucket) -> Self {
        Self(bucket)
    }

    /// Publish a stable, private working file at a previously unused key.
    ///
    /// # Errors
    ///
    /// Refuses paths outside a single project and cannot acknowledge an uncertain PUT.
    pub async fn put_file(&self, path: &str, file: File, size: u64) -> Result<bool, StorageError> {
        file_key(path)?;
        self.check_file_size(size)?;
        self.write(self.0.bucket.put_workspace_file(path, file, size))
            .await
    }

    /// Read and hash exactly `size` bytes of the current working file.
    ///
    /// # Errors
    ///
    /// Refuses an invalid or oversized key or object, an inconclusive read, or an
    /// output error. The caller discards any output on failure.
    pub async fn copy_file(
        &self,
        path: &str,
        size: u64,
        out: &mut (impl AsyncWrite + Unpin),
    ) -> Result<[u8; 32], StorageError> {
        file_key(path)?;
        self.check_file_size(size)?;
        self.read(self.0.bucket.copy_workspace(path, size, None, out))
            .await
    }

    /// Read a bounded current `project.json` and retain its conditional validator.
    ///
    /// # Errors
    ///
    /// Refuses an invalid key, oversized receipt or unverified destination.
    pub async fn read_manifest(&self, path: &str) -> Result<Option<RemoteManifest>, StorageError> {
        manifest_key(path)?;
        self.read(self.0.bucket.read_workspace_manifest(path, MANIFEST_BYTES))
            .await
    }

    /// Create `project.json` or replace only the specified observed version.
    ///
    /// # Errors
    ///
    /// Refuses malformed keys, validators and oversized manifests. A known
    /// conditional rejection returns `false`; an ambiguous write is not retried.
    pub async fn put_manifest(
        &self,
        path: &str,
        bytes: Vec<u8>,
        previous: Option<&RemoteManifest>,
    ) -> Result<bool, StorageError> {
        manifest_key(path)?;
        if u64::try_from(bytes.len()).map_or(true, |size| size > MANIFEST_BYTES) {
            return Err(StorageError::Capacity);
        }
        let tag = match previous {
            Some(previous) if previous.marker == self.0.marker && previous.key == path => {
                Some(validator(previous.tag.as_deref())?)
            }
            Some(_) => return Err(StorageError::Conflict),
            None => None,
        };
        self.write(self.0.bucket.put_workspace_manifest(path, bytes, tag))
            .await
    }

    /// List every object in a single project directory without paginating a changing view.
    ///
    /// # Errors
    ///
    /// Refuses incomplete listings, malformed keys, and keys from other projects.
    pub async fn list(&self, directory: &str) -> Result<Vec<RemoteEntry>, StorageError> {
        let prefix = prefix(directory)?;
        let listing = self.read(self.0.bucket.list_workspace(&prefix)).await?;
        for entry in &listing {
            if !valid_listed_key(relative(&prefix, &entry.key)?, entry.size) {
                return Err(StorageError::Conflict);
            }
        }
        Ok(listing)
    }

    /// Copy and hash the listed version of a working file or `project.json`.
    ///
    /// # Errors
    ///
    /// Refuses a key outside the project, a missing validator, replacement,
    /// a size mismatch or a size above the applicable limit. The manifest has
    /// its own limit, independent of the slot budget for working files.
    /// The caller discards any output on failure.
    pub async fn copy_listed(
        &self,
        directory: &str,
        entry: &RemoteEntry,
        out: &mut (impl AsyncWrite + Unpin),
    ) -> Result<[u8; 32], StorageError> {
        if entry.marker != self.0.marker {
            return Err(StorageError::Conflict);
        }
        let prefix = prefix(directory)?;
        match relative(&prefix, &entry.key)? {
            MANIFEST if entry.size > MANIFEST_BYTES => return Err(StorageError::Unverified),
            MANIFEST => {}
            name if name.split('/').all(portable_component) => self.check_file_size(entry.size)?,
            _ => return Err(StorageError::Conflict),
        }
        let tag = validator(entry.tag.as_deref())?;
        self.read(
            self.0
                .bucket
                .copy_workspace(&entry.key, entry.size, Some(tag), out),
        )
        .await
    }

    fn check_file_size(&self, size: u64) -> Result<(), StorageError> {
        if i64::try_from(size).is_ok_and(|size| size <= self.0.maximum) {
            return Ok(());
        }
        Err(StorageError::Capacity)
    }

    async fn verify(&self) -> Result<(), StorageError> {
        self.0._custody.check()?;
        self.0.bucket.verify().await
    }

    async fn read<T>(
        &self,
        perform: impl Future<Output = Result<T, StorageError>>,
    ) -> Result<T, StorageError> {
        self.verify().await?;
        let result = perform.await;
        self.verify().await?;
        result
    }

    async fn write(
        &self,
        perform: impl Future<Output = Result<bool, StorageError>>,
    ) -> Result<bool, StorageError> {
        self.verify().await?;
        let published = perform.await?;
        self.verify().await.map_err(|error| {
            if published {
                tracing::warn!(%error, "cannot confirm S3 workspace destination after publication");
                StorageError::Uncertain
            } else {
                error
            }
        })?;
        Ok(published)
    }
}

fn valid_listed_key(path: &str, size: u64) -> bool {
    // Prefix and folder marker objects carry no file contents.
    match (path, path.strip_suffix('/')) {
        ("", _) => size == 0,
        (_, Some(folder)) => size == 0 && folder.split('/').all(safe_component),
        (_, None) => path.split('/').all(safe_component),
    }
}

fn safe_component(component: &str) -> bool {
    !matches!(component, "" | "." | "..")
        && !component.contains('\\')
        && !component.chars().any(char::is_control)
}

fn portable_component(component: &str) -> bool {
    safe_component(component)
        && component
            .chars()
            .all(|char| char.is_alphanumeric() || " ()[].-_~".contains(char))
}

fn prefix(directory: &str) -> Result<String, StorageError> {
    if directory.len() < KEY_BYTES && directory.strip_prefix(ROOT).is_some_and(portable_component) {
        return Ok(format!("{directory}/"));
    }
    Err(StorageError::Conflict)
}

fn relative<'a>(prefix: &str, key: &'a str) -> Result<&'a str, StorageError> {
    key.strip_prefix(prefix)
        .filter(|_| key.len() <= KEY_BYTES)
        .ok_or(StorageError::Conflict)
}

fn split_key(path: &str) -> Result<&str, StorageError> {
    let (project, name) = path
        .strip_prefix(ROOT)
        .and_then(|rest| rest.split_once('/'))
        .ok_or(StorageError::Conflict)?;
    if path.len() > KEY_BYTES || !portable_component(project) {
        return Err(StorageError::Conflict);
    }
    Ok(name)
}

fn manifest_key(path: &str) -> Result<(), StorageError> {
    (split_key(path)? == MANIFEST)
        .then_some(())
        .ok_or(StorageError::Conflict)
}

fn file_key(path: &str) -> Result<(), StorageError> {
    let name = split_key(path)?;
    if name
        .split('/')
        .next()
        .is_some_and(|first| !first.eq_ignore_ascii_case(MANIFEST))
        && name.split('/').all(portable_component)
    {
        return Ok(());
    }
    Err(StorageError::Conflict)
}
