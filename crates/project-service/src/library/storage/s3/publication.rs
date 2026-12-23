use aws_sdk_s3::operation::get_object::GetObjectOutput;
use aws_sdk_s3::operation::put_object::builders::PutObjectFluentBuilder;
use aws_sdk_s3::primitives::{ByteStream, Length};
use sha2::{Digest, Sha256};
use tokio::fs::File;
use tokio::io::{AsyncReadExt, AsyncWrite, AsyncWriteExt};

use super::{ApiError, Bucket};
use crate::library::storage::publication::{MANIFEST_LIMIT, ProjectManifest, WorkingFile};

impl Bucket {
    pub(in crate::library::storage) async fn publish_working(
        &self,
        working: WorkingFile,
    ) -> Result<bool, ApiError> {
        let WorkingFile {
            path,
            file,
            size,
            sha256,
        } = working;
        let body = ByteStream::read_from()
            .file(File::from_std(file))
            .length(Length::Exact(size))
            .build()
            .await
            .map_err(ApiError::local_cause("open native working copy"))?;
        let put = self
            .client
            .put_object()
            .bucket(&self.name)
            .key(&path)
            .content_type("application/octet-stream")
            .content_disposition("attachment")
            .if_none_match("*")
            .body(body);
        if published(put).await? {
            return Ok(true);
        }
        // Neither ETag nor caller-controlled object metadata proves equality.
        let Some(object) = self.project_object(&path).await? else {
            return Ok(false);
        };
        let length = object
            .content_length()
            .and_then(|length| u64::try_from(length).ok());
        if length != Some(size) {
            return Ok(false);
        }
        matches_working_copy(object, size, sha256).await
    }

    pub(in crate::library::storage) async fn publish_manifest(
        &self,
        manifest: ProjectManifest,
    ) -> Result<bool, ApiError> {
        let mut put = self
            .client
            .put_object()
            .bucket(&self.name)
            .key(&manifest.path)
            .content_type("application/json");
        if let Some(previous) = self.read_manifest(&manifest.path).await? {
            if !manifest.can_replace(&previous.bytes) {
                // Only an exact replay can succeed without advancing the generation.
                return Ok(previous.bytes == manifest.bytes);
            }
            put = put.if_match(previous.validator()?);
        } else {
            put = put.if_none_match("*");
        }
        if published(put.body(manifest.bytes.clone().into())).await? {
            return Ok(true);
        }
        // Never turn a lost compare-and-swap into an unconditional retry.
        self.matches_manifest(&manifest.path, &manifest.bytes).await
    }

    pub(in crate::library::storage) async fn matches_manifest(
        &self,
        path: &str,
        expected: &[u8],
    ) -> Result<bool, ApiError> {
        Ok(self
            .read_manifest(path)
            .await?
            .is_some_and(|stored| stored.bytes == expected))
    }

    async fn project_object(&self, path: &str) -> Result<Option<GetObjectOutput>, ApiError> {
        let result = self
            .client
            .get_object()
            .bucket(&self.name)
            .key(path)
            .send()
            .await;
        match result {
            Ok(object) => Ok(Some(object)),
            Err(error) if error.as_service_error().is_some_and(|e| e.is_no_such_key()) => Ok(None),
            Err(_) => Err(ApiError::storage("read project directory")),
        }
    }

    async fn read_manifest(&self, path: &str) -> Result<Option<StoredManifest>, ApiError> {
        let Some(object) = self.project_object(path).await? else {
            return Ok(None);
        };
        let mut bytes = Vec::new();
        object
            .body
            .into_async_read()
            .take(MANIFEST_LIMIT as u64 + 1)
            .read_to_end(&mut bytes)
            .await
            .map_err(ApiError::storage_cause("read project manifest"))?;
        Ok(Some(StoredManifest {
            bytes,
            etag: object.e_tag,
        }))
    }
}

async fn matches_working_copy(
    object: GetObjectOutput,
    size: u64,
    sha256: [u8; 32],
) -> Result<bool, ApiError> {
    let (count, digest) = hash_and_copy(object, size, &mut tokio::io::sink()).await?;
    Ok(count == size && digest == sha256)
}

pub(super) async fn hash_and_copy(
    object: GetObjectOutput,
    size: u64,
    output: &mut (impl AsyncWrite + Unpin),
) -> Result<(u64, [u8; 32]), ApiError> {
    let mut hash = Sha256::new();
    let mut body = object.body.into_async_read().take(size + 1);
    let mut buffer = [0; 32 * 1024];
    let mut count = 0;
    loop {
        let n = body
            .read(&mut buffer)
            .await
            .map_err(ApiError::storage_cause("verify working copy"))?;
        if n == 0 {
            break;
        }
        hash.update(&buffer[..n]);
        output
            .write_all(&buffer[..n])
            .await
            .map_err(ApiError::local_cause("copy working file"))?;
        count += n as u64;
    }
    Ok((count, hash.finalize().into()))
}

struct StoredManifest {
    bytes: Vec<u8>,
    etag: Option<String>,
}

impl StoredManifest {
    fn validator(&self) -> Result<&str, ApiError> {
        strong_tag(self.etag.as_deref())
            .ok_or_else(|| ApiError::storage("check project manifest ETag"))
    }
}

pub(super) fn strong_tag(etag: Option<&str>) -> Option<&str> {
    // If-Match requires a single strong tag, not a wildcard or a list.
    etag.filter(|etag| {
        etag.strip_prefix('"')
            .and_then(|s| s.strip_suffix('"'))
            .is_some_and(|tag| !tag.contains('"'))
    })
}

async fn published(put: PutObjectFluentBuilder) -> Result<bool, ApiError> {
    match put.send().await {
        Ok(_) => Ok(true),
        Err(error)
            if error
                .raw_response()
                .is_some_and(|res| matches!(res.status().as_u16(), 409 | 412)) =>
        {
            Ok(false)
        }
        Err(_) => Err(ApiError::storage("publish project file")),
    }
}
