use aws_sdk_s3::operation::get_object::GetObjectOutput;
use aws_sdk_s3::operation::put_object::builders::PutObjectFluentBuilder;
use aws_sdk_s3::primitives::{ByteStream, Length};
#[cfg(any(target_os = "linux", target_os = "macos"))]
use prism3d_contracts::storage::objects_v1::StorageError;
#[cfg(any(target_os = "linux", target_os = "macos"))]
use prism3d_storage::registry::{RemoteManifest, RemoteWorkspace};
use sha2::{Digest, Sha256};
use tokio::fs::File;
use tokio::io::{AsyncReadExt, AsyncWrite, AsyncWriteExt};

use super::{ApiError, Bucket};
use crate::library::storage::publication::{MANIFEST_LIMIT, ProjectManifest, WorkingFile};
#[cfg(any(target_os = "linux", target_os = "macos"))]
use crate::library::storage::{inventory::changed, publication::MANIFEST};

/// Keep the native Projects rules the same regardless of how the bucket was opened.
pub(super) enum Native<'a> {
    Classic(&'a Bucket),
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    Managed(&'a RemoteWorkspace),
}

impl Native<'_> {
    async fn publish_working(&self, working: WorkingFile) -> Result<bool, ApiError> {
        let WorkingFile {
            path,
            file,
            size,
            sha256,
        } = working;
        let created = match self {
            Self::Classic(bucket) => bucket.create_working(&path, file, size).await?,
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            Self::Managed(bucket) => bucket
                .put_file(&path, file, size)
                .await
                .map_err(ApiError::storage_cause("publish working file"))?,
        };
        if created {
            return Ok(true);
        }
        // Neither ETag nor caller-controlled object metadata proves equality.
        match self {
            Self::Classic(bucket) => bucket.matches_working(&path, size, sha256).await,
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            Self::Managed(bucket) => {
                match bucket.copy_file(&path, size, &mut tokio::io::sink()).await {
                    Ok(digest) => Ok(digest == sha256),
                    Err(StorageError::Missing | StorageError::Unverified) => Ok(false),
                    Err(error) => Err(ApiError::storage_cause("verify working file")(error)),
                }
            }
        }
    }

    async fn publish_manifest(&self, manifest: ProjectManifest) -> Result<bool, ApiError> {
        let previous = self.read_manifest(&manifest.path).await?;
        if let Some(previous) = &previous
            && !manifest.can_replace(previous.bytes())
        {
            // Only an exact replay can succeed without advancing the generation.
            return Ok(previous.bytes() == manifest.bytes);
        }
        let published = match self {
            Self::Classic(bucket) => {
                bucket
                    .write_manifest(
                        &manifest,
                        previous
                            .as_ref()
                            .map(StoredManifest::classic_tag)
                            .transpose()?,
                    )
                    .await?
            }
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            Self::Managed(bucket) => bucket
                .put_manifest(
                    &manifest.path,
                    manifest.bytes.clone(),
                    previous.as_ref().map(StoredManifest::managed).transpose()?,
                )
                .await
                .map_err(remote_error("publish project manifest"))?,
        };
        if published {
            return Ok(true);
        }
        // Never turn a lost compare-and-swap into an unconditional retry.
        self.matches_manifest(&manifest.path, &manifest.bytes).await
    }

    async fn matches_manifest(&self, path: &str, expected: &[u8]) -> Result<bool, ApiError> {
        Ok(self
            .read_manifest(path)
            .await?
            .is_some_and(|stored| stored.bytes() == expected))
    }

    async fn read_manifest(&self, path: &str) -> Result<Option<StoredManifest>, ApiError> {
        match self {
            Self::Classic(bucket) => bucket.read_manifest(path).await,
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            Self::Managed(bucket) => bucket
                .read_manifest(path)
                .await
                .map(|result| result.map(StoredManifest::Managed))
                .map_err(remote_error("read project manifest")),
        }
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(in crate::library::storage) async fn publish_working(
    bucket: &RemoteWorkspace,
    working: WorkingFile,
) -> Result<bool, ApiError> {
    Native::Managed(bucket).publish_working(working).await
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(in crate::library::storage) async fn publish_manifest(
    bucket: &RemoteWorkspace,
    manifest: ProjectManifest,
) -> Result<bool, ApiError> {
    Native::Managed(bucket).publish_manifest(manifest).await
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(in crate::library::storage) async fn verify_manifest(
    bucket: &RemoteWorkspace,
    directory: &str,
    expected: &[u8],
) -> Result<(), ApiError> {
    Native::Managed(bucket)
        .matches_manifest(&format!("{directory}/{MANIFEST}"), expected)
        .await?
        .then_some(())
        .ok_or_else(changed)
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(super) fn remote_error(operation: &'static str) -> impl FnOnce(StorageError) -> ApiError {
    move |error| match error {
        StorageError::Conflict | StorageError::Missing | StorageError::Unverified => changed(),
        error => ApiError::storage_cause(operation)(error),
    }
}

impl Bucket {
    pub(in crate::library::storage) async fn publish_working(
        &self,
        working: WorkingFile,
    ) -> Result<bool, ApiError> {
        Native::Classic(self).publish_working(working).await
    }

    pub(in crate::library::storage) async fn publish_manifest(
        &self,
        manifest: ProjectManifest,
    ) -> Result<bool, ApiError> {
        Native::Classic(self).publish_manifest(manifest).await
    }

    pub(in crate::library::storage) async fn matches_manifest(
        &self,
        path: &str,
        expected: &[u8],
    ) -> Result<bool, ApiError> {
        Native::Classic(self).matches_manifest(path, expected).await
    }

    async fn create_working(
        &self,
        path: &str,
        file: std::fs::File,
        size: u64,
    ) -> Result<bool, ApiError> {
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
            .key(path)
            .content_type("application/octet-stream")
            .content_disposition("attachment")
            .if_none_match("*")
            .body(body);
        published(put).await
    }

    async fn matches_working(
        &self,
        path: &str,
        size: u64,
        sha256: [u8; 32],
    ) -> Result<bool, ApiError> {
        let Some(object) = self.project_object(path).await? else {
            return Ok(false);
        };
        let length = object
            .content_length()
            .and_then(|length| u64::try_from(length).ok());
        if length != Some(size) {
            return Ok(false);
        }
        let (count, digest) = hash_and_copy(object, size, &mut tokio::io::sink()).await?;
        Ok(count == size && digest == sha256)
    }

    async fn write_manifest(
        &self,
        manifest: &ProjectManifest,
        previous: Option<&str>,
    ) -> Result<bool, ApiError> {
        let put = self
            .client
            .put_object()
            .bucket(&self.name)
            .key(&manifest.path)
            .content_type("application/json");
        let put = match previous {
            Some(tag) => put.if_match(tag),
            None => put.if_none_match("*"),
        };
        published(put.body(manifest.bytes.clone().into())).await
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
        Ok(Some(StoredManifest::Classic {
            bytes,
            etag: object.e_tag,
        }))
    }
}

pub(super) async fn hash_and_copy(
    object: GetObjectOutput,
    size: u64,
    output: &mut (impl AsyncWrite + Unpin),
) -> Result<(u64, [u8; 32]), ApiError> {
    let mut hash = Sha256::new();
    let mut body = object.body.into_async_read().take(size + 1);
    // Do not multiply a stack buffer across the nested async inventory calls.
    let mut buffer = vec![0; 32 * 1024];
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

enum StoredManifest {
    Classic {
        bytes: Vec<u8>,
        etag: Option<String>,
    },
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    Managed(RemoteManifest),
}

impl StoredManifest {
    fn bytes(&self) -> &[u8] {
        match self {
            Self::Classic { bytes, .. } => bytes,
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            Self::Managed(manifest) => manifest.bytes(),
        }
    }

    fn classic_tag(&self) -> Result<&str, ApiError> {
        match self {
            Self::Classic { etag, .. } => strong_tag(etag.as_deref()),
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            Self::Managed(_) => None,
        }
        .ok_or_else(|| ApiError::storage("check project manifest ETag"))
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn managed(&self) -> Result<&RemoteManifest, ApiError> {
        match self {
            Self::Classic { .. } => Err(ApiError::internal("resolve project manifest validator")),
            Self::Managed(manifest) => Ok(manifest),
        }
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
