use std::collections::BTreeMap;
use std::time::SystemTime;

use aws_sdk_s3::operation::get_object::GetObjectOutput;
use aws_sdk_s3::operation::list_objects_v2::ListObjectsV2Output;
use aws_sdk_s3::types::Object;
#[cfg(any(target_os = "linux", target_os = "macos"))]
use prism3d_storage::registry::{RemoteEntry, RemoteWorkspace};
use tokio::fs::File;
use tokio::io::{AsyncSeekExt, AsyncWrite, AsyncWriteExt};

#[cfg(any(target_os = "linux", target_os = "macos"))]
use super::publication::remote_error;
use super::publication::{Native, hash_and_copy, strong_tag};
use super::{ApiError, Bucket};
use crate::library::storage::inventory::{self, changed};
use crate::library::storage::{Observed, blocking, publication::MANIFEST};

type Listing = BTreeMap<String, Entry>;

impl Bucket {
    pub(in crate::library::storage) async fn scan_working(
        &self,
        directory: &str,
        expected: &[u8],
    ) -> Result<Vec<Observed>, ApiError> {
        Native::Classic(self)
            .scan_working(directory, expected)
            .await
    }

    pub(in crate::library::storage) async fn snapshot_working(
        &self,
        directory: &str,
        path: &str,
        sha256: &str,
        expected: &[u8],
        minimum: u64,
    ) -> Result<std::fs::File, ApiError> {
        Native::Classic(self)
            .snapshot_working(directory, path, sha256, expected, minimum)
            .await
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(in crate::library::storage) async fn scan_working(
    bucket: &RemoteWorkspace,
    directory: &str,
    expected: &[u8],
) -> Result<Vec<Observed>, ApiError> {
    Native::Managed(bucket)
        .scan_working(directory, expected)
        .await
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(in crate::library::storage) async fn snapshot_working(
    bucket: &RemoteWorkspace,
    directory: &str,
    path: &str,
    sha256: &str,
    expected: &[u8],
    minimum: u64,
) -> Result<std::fs::File, ApiError> {
    Native::Managed(bucket)
        .snapshot_working(directory, path, sha256, expected, minimum)
        .await
}

impl Native<'_> {
    async fn scan_working(
        &self,
        directory: &str,
        expected: &[u8],
    ) -> Result<Vec<Observed>, ApiError> {
        let listing = self.project_listing(directory, expected).await?;
        let mut files = Vec::new();
        for (path, object) in &listing {
            if inventory::eligible(directory, path.strip_suffix('/').unwrap_or(path)) {
                files.push(self.observe(directory, path, object).await?);
            }
        }
        self.check_unchanged(directory, expected, listing).await?;
        Ok(files)
    }

    async fn observe(
        &self,
        directory: &str,
        path: &str,
        object: &Entry,
    ) -> Result<Observed, ApiError> {
        let size = object.size()?;
        let mut file = Observed::pending(path.to_owned(), size);
        if inventory::hashable(size) {
            file.quiet_seconds = object.quiet_seconds()?;
            file.sha256 = Some(hex::encode(
                self.copy(directory, object, &mut tokio::io::sink()).await?,
            ));
        }
        Ok(file)
    }

    async fn snapshot_working(
        &self,
        directory: &str,
        path: &str,
        sha256: &str,
        expected: &[u8],
        minimum: u64,
    ) -> Result<std::fs::File, ApiError> {
        let listing = self.project_listing(directory, expected).await?;
        let object = listing.get(path).ok_or_else(changed)?;
        if !inventory::hashable(object.size()?) || object.quiet_seconds()? < minimum {
            return Err(changed());
        }
        let mut copy =
            File::from_std(blocking("create working snapshot", tempfile::tempfile).await?);
        if hex::encode(self.copy(directory, object, &mut copy).await?) != sha256 {
            return Err(changed());
        }
        copy.flush()
            .await
            .map_err(ApiError::local_cause("flush working snapshot"))?;
        copy.rewind()
            .await
            .map_err(ApiError::local_cause("rewind working snapshot"))?;
        self.check_unchanged(directory, expected, listing).await?;
        Ok(copy.into_std().await)
    }

    async fn check_unchanged(
        &self,
        directory: &str,
        expected: &[u8],
        listing: Listing,
    ) -> Result<(), ApiError> {
        if self.project_listing(directory, expected).await? != listing {
            return Err(changed());
        }
        Ok(())
    }

    async fn copy(
        &self,
        _directory: &str,
        object: &Entry,
        out: &mut (impl AsyncWrite + Unpin),
    ) -> Result<[u8; 32], ApiError> {
        match (self, object) {
            (Self::Classic(bucket), Entry::Classic(object)) => {
                let response = bucket.versioned(object).await?;
                let size = classic_size(object)?;
                let (count, hash) = hash_and_copy(response, size, out).await?;
                (count == size).then_some(hash).ok_or_else(changed)
            }
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            (Self::Managed(bucket), Entry::Managed(object)) => bucket
                .copy_listed(_directory, object, out)
                .await
                .map_err(remote_error("read listed working object")),
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            (Self::Classic(_), Entry::Managed(_)) | (Self::Managed(_), Entry::Classic(_)) => {
                Err(changed())
            }
        }
    }

    /// Read a complete view, then verify that view's exact manifest bytes.
    async fn project_listing(&self, directory: &str, expected: &[u8]) -> Result<Listing, ApiError> {
        let prefix = format!("{directory}/");
        let entries = match self {
            Self::Classic(bucket) => bucket.classic_listing(&prefix).await?,
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            Self::Managed(bucket) => bucket
                .list(directory)
                .await
                .map_err(remote_error("list working directory"))?
                .into_iter()
                .map(Entry::Managed)
                .collect(),
        };
        let mut listing = Listing::new();
        for object in entries {
            let path = object
                .key()
                .and_then(|key| key.strip_prefix(&prefix))
                .ok_or_else(changed)?;
            check_path(directory, path, object.size()?)?;
            if listing.insert(path.to_owned(), object).is_some() {
                return Err(changed());
            }
        }
        check_ancestors(&listing)?;
        let manifest = listing.get(MANIFEST).ok_or_else(changed)?;
        self.check_manifest(directory, manifest, expected).await?;
        Ok(listing)
    }

    async fn check_manifest(
        &self,
        directory: &str,
        manifest: &Entry,
        expected: &[u8],
    ) -> Result<(), ApiError> {
        if manifest.size()? != expected.len() as u64 {
            return Err(changed());
        }
        let mut bytes = Vec::new();
        self.copy(directory, manifest, &mut bytes).await?;
        if bytes != expected {
            return Err(changed());
        }
        Ok(())
    }
}

impl Bucket {
    async fn versioned(&self, object: &Object) -> Result<GetObjectOutput, ApiError> {
        let tag = strong_tag(object.e_tag()).ok_or_else(changed)?;
        let response = self
            .client
            .get_object()
            .bucket(&self.name)
            .key(object.key().ok_or_else(changed)?)
            .if_match(tag)
            .send()
            .await
            .map_err(
                |error| match error.raw_response().map(|r| r.status().as_u16()) {
                    Some(404 | 409 | 412) => changed(),
                    _ => ApiError::storage("read working object"),
                },
            )?;
        if response.e_tag() != Some(tag) || response.content_length() != object.size() {
            return Err(changed());
        }
        Ok(response)
    }

    async fn classic_listing(&self, prefix: &str) -> Result<Vec<Entry>, ApiError> {
        let page = self
            .client
            .list_objects_v2()
            .bucket(&self.name)
            .prefix(prefix)
            .max_keys(i32::try_from(inventory::ENTRIES).unwrap_or(i32::MAX))
            .send()
            .await
            .map_err(ApiError::storage_cause("list working directory"))?;
        check_page(&page, prefix)?;
        Ok(page
            .contents
            .unwrap_or_default()
            .into_iter()
            .map(Entry::Classic)
            .collect())
    }
}

#[derive(PartialEq)]
enum Entry {
    Classic(Object),
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    Managed(RemoteEntry),
}

impl Entry {
    fn key(&self) -> Option<&str> {
        match self {
            Self::Classic(object) => object.key(),
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            Self::Managed(object) => Some(object.key()),
        }
    }

    fn size(&self) -> Result<u64, ApiError> {
        match self {
            Self::Classic(object) => classic_size(object),
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            Self::Managed(object) => Ok(object.size()),
        }
    }

    fn quiet_seconds(&self) -> Result<u64, ApiError> {
        let modified = match self {
            Self::Classic(object) => {
                let time = *object.last_modified().ok_or_else(changed)?;
                SystemTime::try_from(time).map_err(|_unrepresentable_time| changed())?
            }
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            Self::Managed(object) => object.modified().ok_or_else(changed)?,
        };
        Ok(inventory::quiet_seconds(modified))
    }
}

/// An S3 key can be both an object and a directory. Such a listing cannot
/// be represented on a filesystem, even if the descendant is ignored.
fn check_ancestors(listing: &Listing) -> Result<(), ApiError> {
    for path in listing.keys() {
        if path
            .match_indices('/')
            .any(|(i, _)| listing.contains_key(&path[..i]))
        {
            return Err(changed());
        }
    }
    Ok(())
}

fn check_page(page: &ListObjectsV2Output, prefix: &str) -> Result<(), ApiError> {
    if !complete_listing(page) || page.prefix() != Some(prefix) || !valid_count(page) {
        return Err(changed());
    }
    Ok(())
}

fn valid_count(page: &ListObjectsV2Output) -> bool {
    let count = page.contents().len();
    let reported = page.key_count().and_then(|keys| usize::try_from(keys).ok());
    count <= inventory::ENTRIES && reported == Some(count)
}

fn complete_listing(page: &ListObjectsV2Output) -> bool {
    page.is_truncated() == Some(false)
        && page.next_continuation_token().is_none()
        && page.common_prefixes().is_empty()
}

// A zero-byte folder marker may describe the project root itself.
fn listed_name(path: &str, size: u64) -> Result<Option<&str>, ApiError> {
    match (path, path.strip_suffix('/'), size) {
        ("", _, 0) => Ok(None),
        (_, Some(folder), 0) => Ok(Some(folder)),
        (_, Some(_), _) => Err(changed()),
        (_, None, _) => Ok(Some(path)),
    }
}

fn check_path(directory: &str, path: &str, size: u64) -> Result<(), ApiError> {
    let Some(path) = listed_name(path, size)? else {
        return Ok(());
    };
    if !inventory::ignored(path) && !inventory::eligible(directory, path) {
        return Err(changed());
    }
    Ok(())
}

fn classic_size(object: &Object) -> Result<u64, ApiError> {
    object
        .size()
        .and_then(|n| n.try_into().ok())
        .ok_or_else(changed)
}
