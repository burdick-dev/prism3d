//! Wire operations used only by the verified `Projects/` workspace capability.

use std::fs::File as StdFile;
use std::time::SystemTime;

use aws_sdk_s3::operation::get_object::GetObjectOutput;
use aws_sdk_s3::primitives::{ByteStream, Length};
use prism3d_contracts::storage::objects_v1::StorageError;
use sha2::{Digest, Sha256};
use tokio::fs::File;
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWrite, AsyncWriteExt};
use tracing::instrument::WithSubscriber;
use uuid::Uuid;

use super::{
    Bucket, checked_put_length, has_exact_length, request_timeout, transfer_timeout, unavailable_io,
};

#[cfg(test)]
mod tests;

// One non-delimited page must describe the whole project, including ignored keys.
const PAGE_KEYS: i32 = 1000;
// Keep transfer buffers out of nested SDK and inventory futures.
const COPY_CHUNK: usize = 32 * 1024;

/// A listed object's metadata and opaque conditional read validator.
#[derive(PartialEq, Eq)]
pub struct RemoteEntry {
    pub(crate) marker: Uuid,
    pub(crate) key: String,
    pub(crate) size: u64,
    pub(crate) modified: Option<SystemTime>,
    pub(crate) tag: Option<String>,
}

/// Exact bytes as observed at a manifest key, with its opaque write validator.
pub struct RemoteManifest {
    pub(crate) marker: Uuid,
    pub(crate) key: String,
    pub(crate) bytes: Vec<u8>,
    pub(crate) tag: Option<String>,
}

impl RemoteEntry {
    /// The full key returned by the complete, prefix-checked listing.
    #[must_use]
    pub fn key(&self) -> &str {
        &self.key
    }

    /// The exact length used when reading this listed object.
    #[must_use]
    pub fn size(&self) -> u64 {
        self.size
    }

    /// The modification time supplied by the listing, if present.
    #[must_use]
    pub fn modified(&self) -> Option<SystemTime> {
        self.modified
    }
}

impl RemoteManifest {
    /// The exact bytes read from this manifest.
    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }
}

pub(crate) fn validator(tag: Option<&str>) -> Result<&str, StorageError> {
    // If-Match accepts one strong entity tag, never a wildcard, weak tag or list.
    tag.filter(|tag| {
        tag.strip_prefix('"')
            .and_then(|inner| inner.strip_suffix('"'))
            .is_some_and(|inner| {
                inner
                    .bytes()
                    .all(|byte| byte == b'!' || (b'#'..=b'~').contains(&byte))
            })
    })
    .ok_or(StorageError::Unverified)
}

impl Bucket {
    pub(crate) async fn list_workspace(
        &self,
        prefix: &str,
    ) -> Result<Vec<RemoteEntry>, StorageError> {
        let page = self
            .client
            .list_objects_v2()
            .bucket(&self.name)
            .prefix(prefix)
            .max_keys(PAGE_KEYS)
            .send()
            .with_subscriber(tracing::Dispatch::none())
            .await
            .map_err(|_sdk| StorageError::Unavailable)?;
        let count =
            i32::try_from(page.contents().len()).map_err(|_overflow| StorageError::Conflict)?;
        if page.is_truncated() != Some(false)
            || page.next_continuation_token().is_some()
            || !page.common_prefixes().is_empty()
            || page.prefix() != Some(prefix)
            || page.key_count() != Some(count)
            || count > PAGE_KEYS
        {
            return Err(StorageError::Conflict);
        }
        page.contents
            .unwrap_or_default()
            .into_iter()
            .map(|object| {
                let key = object.key.ok_or(StorageError::Conflict)?;
                let size = object.size.and_then(|n| u64::try_from(n).ok());
                let modified = object
                    .last_modified
                    .map(SystemTime::try_from)
                    .transpose()
                    .map_err(|_time| StorageError::Conflict)?;
                Ok(RemoteEntry {
                    marker: self.marker,
                    key,
                    size: size.ok_or(StorageError::Conflict)?,
                    modified,
                    tag: object.e_tag,
                })
            })
            .collect()
    }

    pub(crate) async fn put_workspace_file(
        &self,
        key: &str,
        file: StdFile,
        size: u64,
    ) -> Result<bool, StorageError> {
        let length = checked_put_length(size)?;
        let mut file = File::from_std(file);
        let meta = file.metadata().await.map_err(unavailable_io)?;
        if !meta.is_file() || meta.len() != size {
            return Err(StorageError::Unverified);
        }
        file.rewind().await.map_err(unavailable_io)?;
        let body = ByteStream::read_from()
            .file(file)
            .length(Length::Exact(size))
            .build()
            .await
            .map_err(|_sdk| StorageError::Unavailable)?;
        self.put_workspace(key, length, body, None, "application/octet-stream")
            .await
    }

    pub(crate) async fn put_workspace_manifest(
        &self,
        key: &str,
        bytes: Vec<u8>,
        tag: Option<&str>,
    ) -> Result<bool, StorageError> {
        let size = u64::try_from(bytes.len()).map_err(|_overflow| StorageError::Capacity)?;
        let length = checked_put_length(size)?;
        self.put_workspace(key, length, bytes.into(), tag, "application/json")
            .await
    }

    async fn put_workspace(
        &self,
        key: &str,
        length: i64,
        body: ByteStream,
        tag: Option<&str>,
        mime: &str,
    ) -> Result<bool, StorageError> {
        let put = self
            .client
            .put_object()
            .bucket(&self.name)
            .key(key)
            .content_length(length)
            .content_type(mime)
            .body(body);
        let put = match tag {
            Some(tag) => put.if_match(tag),
            None => put.if_none_match("*"),
        }
        .set_content_disposition((mime == "application/octet-stream").then(|| "attachment".into()));
        match put
            .customize()
            .config_override(
                aws_sdk_s3::Config::builder()
                    .timeout_config(request_timeout(length.unsigned_abs())),
            )
            .send()
            .with_subscriber(tracing::Dispatch::none())
            .await
        {
            Ok(_) => Ok(true),
            Err(error)
                if error
                    .raw_response()
                    .is_some_and(|response| matches!(response.status().as_u16(), 409 | 412)) =>
            {
                Ok(false)
            }
            Err(_sdk) => Err(StorageError::Uncertain),
        }
    }

    pub(crate) async fn read_workspace_manifest(
        &self,
        key: &str,
        maximum: u64,
    ) -> Result<Option<RemoteManifest>, StorageError> {
        let Some(response) = self.fetch(key).await? else {
            return Ok(None);
        };
        let size = response
            .content_length()
            .and_then(|n| u64::try_from(n).ok())
            .filter(|n| *n <= maximum)
            .ok_or(StorageError::Unverified)?;
        let tag = response.e_tag().map(ToOwned::to_owned);
        let mut bytes = Vec::new();
        copy(response, size, &mut bytes).await?;
        Ok(Some(RemoteManifest {
            marker: self.marker,
            key: key.to_owned(),
            bytes,
            tag,
        }))
    }

    pub(crate) async fn copy_workspace(
        &self,
        key: &str,
        size: u64,
        tag: Option<&str>,
        out: &mut (impl AsyncWrite + Unpin),
    ) -> Result<[u8; 32], StorageError> {
        let response = match tag {
            Some(tag) => self.fetch_listed(key, tag).await?,
            None => self.fetch(key).await?.ok_or(StorageError::Missing)?,
        };
        copy(response, size, out).await
    }

    async fn fetch_listed(&self, key: &str, tag: &str) -> Result<GetObjectOutput, StorageError> {
        let response = self
            .client
            .get_object()
            .bucket(&self.name)
            .key(key)
            .if_match(tag)
            .send()
            .with_subscriber(tracing::Dispatch::none())
            .await
            .map_err(
                |error| match error.raw_response().map(|r| r.status().as_u16()) {
                    Some(404 | 409 | 412) => StorageError::Conflict,
                    _ => StorageError::Unavailable,
                },
            )?;
        if response.e_tag() != Some(tag) {
            return Err(StorageError::Unverified);
        }
        Ok(response)
    }
}

async fn copy(
    response: GetObjectOutput,
    size: u64,
    output: &mut (impl AsyncWrite + Unpin),
) -> Result<[u8; 32], StorageError> {
    if !has_exact_length(&response, size) {
        return Err(StorageError::Unverified);
    }
    tokio::time::timeout(transfer_timeout(size), copy_body(response, size, output))
        .await
        .map_err(|_elapsed| StorageError::Unavailable)?
}

async fn copy_body(
    response: GetObjectOutput,
    size: u64,
    output: &mut (impl AsyncWrite + Unpin),
) -> Result<[u8; 32], StorageError> {
    let mut hash = Sha256::new();
    let mut body = response.body.into_async_read().take(size);
    let mut buffer = vec![0; COPY_CHUNK];
    loop {
        let count = body.read(&mut buffer).await.map_err(unavailable_io)?;
        if count == 0 {
            break;
        }
        hash.update(&buffer[..count]);
        output
            .write_all(&buffer[..count])
            .await
            .map_err(unavailable_io)?;
    }
    if body.limit() != 0
        || body
            .into_inner()
            .read(&mut [0])
            .await
            .map_err(unavailable_io)?
            != 0
    {
        return Err(StorageError::Unverified);
    }
    Ok(hash.finalize().into())
}
