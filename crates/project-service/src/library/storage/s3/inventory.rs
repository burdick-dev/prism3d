use std::collections::BTreeMap;
use std::time::SystemTime;

use aws_sdk_s3::operation::get_object::GetObjectOutput;
use aws_sdk_s3::operation::list_objects_v2::ListObjectsV2Output;
use aws_sdk_s3::types::Object;
use tokio::fs::File;
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWrite, AsyncWriteExt};

use super::publication::{hash_and_copy, strong_tag};
use super::{ApiError, Bucket};
use crate::library::storage::inventory::{self, changed};
use crate::library::storage::{Observed, blocking, publication::MANIFEST};

type Listing = BTreeMap<String, Object>;

impl Bucket {
    pub(in crate::library::storage) async fn scan_working(
        &self,
        directory: &str,
        expected: &[u8],
    ) -> Result<Vec<Observed>, ApiError> {
        let listing = self.project_listing(directory, expected).await?;
        let mut remaining = inventory::HASH_BUDGET;
        let mut files = Vec::new();
        for (path, object) in &listing {
            if inventory::eligible(directory, path.strip_suffix('/').unwrap_or(path)) {
                files.push(self.observe(path, object, &mut remaining).await?);
            }
        }
        self.check_unchanged(directory, expected, listing).await?;
        Ok(files)
    }

    async fn observe(
        &self,
        path: &str,
        object: &Object,
        remaining: &mut u64,
    ) -> Result<Observed, ApiError> {
        let size = size(object)?;
        let mut file = Observed::pending(path.to_owned(), size);
        if inventory::hashable(size) {
            *remaining = remaining.checked_sub(size).ok_or_else(changed)?;
            file.quiet_seconds = quiet_seconds(object)?;
            file.sha256 = Some(self.copy(object, &mut tokio::io::sink()).await?);
        }
        Ok(file)
    }

    pub(in crate::library::storage) async fn snapshot_working(
        &self,
        directory: &str,
        path: &str,
        sha256: &str,
        expected: &[u8],
        minimum: u64,
    ) -> Result<std::fs::File, ApiError> {
        let listing = self.project_listing(directory, expected).await?;
        let object = listing.get(path).ok_or_else(changed)?;
        if !inventory::hashable(size(object)?) || quiet_seconds(object)? < minimum {
            return Err(changed());
        }
        let mut copy =
            File::from_std(blocking("create working snapshot", tempfile::tempfile).await?);
        if self.copy(object, &mut copy).await? != sha256 {
            return Err(changed());
        }
        copy.flush()
            .await
            .map_err(|_| ApiError::local("flush working snapshot"))?;
        copy.rewind()
            .await
            .map_err(|_| ApiError::local("rewind working snapshot"))?;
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
        object: &Object,
        out: &mut (impl AsyncWrite + Unpin),
    ) -> Result<String, ApiError> {
        let response = self.versioned(object).await?;
        let size = size(object)?;
        let (count, hash) = hash_and_copy(response, size, out).await?;
        if count != size {
            return Err(changed());
        }
        Ok(hex::encode(hash))
    }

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

    /// No delimiter: one page must account for every object at every depth.
    /// A second listing after reading detects replacement during the scan.
    async fn project_listing(&self, directory: &str, expected: &[u8]) -> Result<Listing, ApiError> {
        let prefix = format!("{directory}/");
        let page = self
            .client
            .list_objects_v2()
            .bucket(&self.name)
            .prefix(&prefix)
            .max_keys(inventory::ENTRIES as i32)
            .send()
            .await
            .map_err(|_| ApiError::storage("list working directory"))?;
        check_page(&page, &prefix)?;
        let mut listing = Listing::new();
        for object in page.contents.unwrap_or_default() {
            let path = object
                .key()
                .and_then(|key| key.strip_prefix(&prefix))
                .ok_or_else(changed)?;
            check_path(directory, path, size(&object)?)?;
            if listing.insert(path.to_owned(), object).is_some() {
                return Err(changed());
            }
        }
        check_ancestors(&listing)?;
        let manifest = listing.get(MANIFEST).ok_or_else(changed)?;
        self.check_manifest(manifest, expected).await?;
        Ok(listing)
    }

    async fn check_manifest(&self, manifest: &Object, expected: &[u8]) -> Result<(), ApiError> {
        if size(manifest)? != expected.len() as u64 {
            return Err(changed());
        }
        let mut bytes = Vec::new();
        self.versioned(manifest)
            .await?
            .body
            .into_async_read()
            .take(expected.len() as u64 + 1)
            .read_to_end(&mut bytes)
            .await
            .map_err(|_| ApiError::storage("read working manifest"))?;
        if bytes != expected {
            return Err(changed());
        }
        Ok(())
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
    count <= inventory::ENTRIES && page.key_count() == Some(count as i32)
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

fn size(object: &Object) -> Result<u64, ApiError> {
    object
        .size()
        .and_then(|n| n.try_into().ok())
        .ok_or_else(changed)
}

fn quiet_seconds(object: &Object) -> Result<u64, ApiError> {
    let time = *object.last_modified().ok_or_else(changed)?;
    let modified = SystemTime::try_from(time).map_err(|_| changed())?;
    Ok(inventory::quiet_seconds(modified))
}
