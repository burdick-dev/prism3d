mod cleanup;
mod inventory;
mod publication;

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(super) use inventory::{scan_working, snapshot_working};
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(super) use publication::{publish_manifest, publish_working, verify_manifest};

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

use aws_sdk_s3::Client;
use aws_sdk_s3::config::retry::RetryConfig;
use aws_sdk_s3::config::timeout::TimeoutConfig;
use aws_sdk_s3::config::{
    BehaviorVersion, Credentials, Region, RequestChecksumCalculation, ResponseChecksumValidation,
};
use aws_sdk_s3::operation::get_object::GetObjectOutput;
use aws_sdk_s3::primitives::ByteStream;
use tempfile::TempDir;
use tokio::fs::File;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use super::{ApiError, Destination, DestinationId, destination};
use crate::three_mf::{BlobKey, StagedPackage};

#[derive(Clone)]
pub(crate) enum Storage {
    Bundled(Option<Bucket>),
    Configured(Bucket),
    Misconfigured,
}

impl Default for Storage {
    fn default() -> Self {
        Self::Bundled(None)
    }
}

impl Storage {
    pub(crate) fn from_lookup(
        lookup: impl Fn(&str) -> Option<String>,
        bundled_credentials: Option<&Path>,
    ) -> Self {
        let env = |name| lookup(name).filter(|value| !value.is_empty());
        let Some(name) = env("PROJECT_S3_BUCKET") else {
            // An explicit deployment still needs a bucket name. Do not combine
            // any of its options with the bundled bucket or credential files.
            if [
                "PROJECT_S3_ENDPOINT",
                "PROJECT_S3_REGION",
                "PROJECT_S3_ACCESS_KEY_ID",
                "PROJECT_S3_SECRET_ACCESS_KEY",
            ]
            .into_iter()
            .any(|key| env(key).is_some())
            {
                return Self::Misconfigured;
            }
            return bundled_credentials.map_or_else(Self::default, Self::from_bundled);
        };
        let credentials = (
            env("PROJECT_S3_ACCESS_KEY_ID"),
            env("PROJECT_S3_SECRET_ACCESS_KEY"),
        );
        let (Some(access_key), Some(secret_key)) = credentials else {
            tracing::warn!(
                "Projects storage needs PROJECT_S3_ACCESS_KEY_ID and PROJECT_S3_SECRET_ACCESS_KEY"
            );
            return Self::Misconfigured;
        };
        let region = env("PROJECT_S3_REGION").unwrap_or_else(|| "us-east-1".into());
        let Some(endpoint) = destination::canonical_endpoint(env("PROJECT_S3_ENDPOINT").as_deref())
        else {
            tracing::warn!("PROJECT_S3_ENDPOINT must be an HTTP or HTTPS origin");
            return Self::Misconfigured;
        };
        Self::Configured(Bucket::new(
            &Destination {
                endpoint,
                bucket: name,
                region,
            },
            access_key,
            secret_key,
            "managed",
        ))
    }

    fn from_bundled(dir: &Path) -> Self {
        let read_key = |name| {
            std::fs::read_to_string(dir.join(name))
                .ok()
                .map(|key| key.trim().to_owned())
                .filter(|key| !key.is_empty())
        };
        let (Some(access_key), Some(secret_key)) = (read_key("access-key"), read_key("secret-key"))
        else {
            tracing::warn!("Projects could not read both bundled storage credential files");
            return Self::Bundled(None);
        };
        Self::Bundled(Some(Bucket::new(
            &Self::bundled_destination(),
            access_key,
            secret_key,
            "bundled",
        )))
    }

    pub(in crate::library) fn bundled_destination() -> Destination {
        Destination {
            endpoint: Some("http://rustfs:9000".into()),
            bucket: "prism3d-projects".into(),
            region: "us-east-1".into(),
        }
    }

    pub(in crate::library) fn deployment_bucket(&self) -> Option<&Bucket> {
        match self {
            Self::Bundled(Some(bucket)) | Self::Configured(bucket) => Some(bucket),
            Self::Bundled(None) | Self::Misconfigured => None,
        }
    }
}

#[derive(Clone)]
pub(crate) struct Bucket {
    client: Client,
    name: String,
    pub(in crate::library) id: DestinationId,
}

impl Bucket {
    pub(in crate::library) fn new(
        destination: &Destination,
        access_key: String,
        secret_key: String,
        mode: &str,
    ) -> Self {
        let mut config = aws_sdk_s3::Config::builder()
            .behavior_version(BehaviorVersion::latest())
            .region(Region::new(destination.region.clone()))
            .credentials_provider(Credentials::new(
                access_key, secret_key, None, None, "prism3d",
            ))
            .timeout_config(
                TimeoutConfig::builder()
                    .connect_timeout(Duration::from_secs(5))
                    .operation_timeout(Duration::from_secs(60))
                    .build(),
            )
            // Parts are independently verified on rebuild. Avoid optional checksum
            // trailers that some S3-compatible servers don't accept on streaming PUT.
            .request_checksum_calculation(RequestChecksumCalculation::WhenRequired)
            .response_checksum_validation(ResponseChecksumValidation::WhenRequired);
        if let Some(endpoint) = &destination.endpoint {
            config = config.endpoint_url(endpoint).force_path_style(true);
        }
        Self {
            client: Client::from_conf(config.build()),
            name: destination.bucket.clone(),
            id: destination.id(mode),
        }
    }

    pub(in crate::library) async fn head(&self) -> bool {
        // The SDK's Hyper transport does not follow HTTP redirects. Also never
        // retry this probe, so an error cannot lead to a second signed request.
        self.client
            .head_bucket()
            .bucket(&self.name)
            .customize()
            .config_override(
                aws_sdk_s3::Config::builder()
                    .retry_config(RetryConfig::disabled())
                    .timeout_config(
                        TimeoutConfig::builder()
                            .connect_timeout(Duration::from_secs(3))
                            .operation_timeout(Duration::from_secs(8))
                            .build(),
                    ),
            )
            .send()
            .await
            .is_ok()
    }

    pub(super) async fn put(&self, staged: &StagedPackage) -> Result<BTreeSet<BlobKey>, ApiError> {
        let mut reused = BTreeSet::new();
        for (key, path) in staged.blobs() {
            let body = ByteStream::from_path(path)
                .await
                .map_err(ApiError::local_cause("read staged part"))?;
            if !self.put_blob(key, body).await? {
                reused.insert(key);
            }
        }
        Ok(reused)
    }

    pub(super) async fn put_parts(
        &self,
        files: impl Iterator<Item = (BlobKey, PathBuf)>,
    ) -> Result<(), ApiError> {
        for (key, path) in files {
            self.put_spooled(key, path).await?;
        }
        Ok(())
    }

    pub(super) async fn put_spooled(&self, key: BlobKey, path: PathBuf) -> Result<bool, ApiError> {
        self.put_blob(key, spooled_body(path).await?).await
    }

    /// False means the conditional write found an existing object, not that
    /// its contents have been verified.
    async fn put_blob(&self, key: BlobKey, body: ByteStream) -> Result<bool, ApiError> {
        let result = self
            .client
            .put_object()
            .bucket(&self.name)
            .key(object_key(key))
            .content_type("application/gzip")
            .if_none_match("*")
            .body(body)
            .send()
            .await;
        match result {
            Ok(_) => Ok(true),
            Err(error)
                if error
                    .raw_response()
                    .is_some_and(|res| res.status().as_u16() == 412) =>
            {
                Ok(false)
            }
            Err(_) => Err(ApiError::storage("store part")),
        }
    }

    pub(in crate::library) async fn fetch(
        &self,
        keys: impl Iterator<Item = BlobKey>,
        mut remaining: u64,
    ) -> Result<TempDir, ApiError> {
        let directory = tokio::task::spawn_blocking(tempfile::tempdir)
            .await
            .map_err(ApiError::local_cause("create part temp directory"))?
            .map_err(ApiError::local_cause("create part temp directory"))?;
        for key in keys {
            remaining -= self.fetch_part(&directory, key, remaining).await?;
        }
        Ok(directory)
    }

    async fn fetch_part(
        &self,
        directory: &TempDir,
        key: BlobKey,
        remaining: u64,
    ) -> Result<u64, ApiError> {
        let response = self.object(key, None).await?;
        let size = compressed_size(&response)?
            .filter(|size| *size <= remaining)
            .ok_or_else(|| ApiError::storage("check compressed part size"))?;
        let mut blob = File::create(directory.path().join(key.to_string()))
            .await
            .map_err(ApiError::local_cause("create part spool"))?;
        let mut stream = response.body.into_async_read().take(size + 1);
        let copied = tokio::io::copy(&mut stream, &mut blob)
            .await
            .map_err(ApiError::storage_cause("spool part"))?;
        if copied != size {
            return Err(ApiError::storage("check compressed part size"));
        }
        blob.flush()
            .await
            .map_err(ApiError::local_cause("flush part spool"))?;
        Ok(copied)
    }

    pub(in crate::library) async fn read_small_part(
        &self,
        key: BlobKey,
        maximum: u64,
    ) -> Result<Option<Vec<u8>>, ApiError> {
        let response = self.object(key, None).await?;
        let Some(size) = compressed_size(&response)?.filter(|size| *size <= maximum) else {
            return Ok(None);
        };
        read_preview(response, size, size + 1).await.map(Some)
    }

    pub(in crate::library) async fn read_part_prefix(
        &self,
        key: BlobKey,
        maximum: u64,
    ) -> Result<Vec<u8>, ApiError> {
        let response = self
            .object(key, Some(format!("bytes=0-{}", maximum - 1)))
            .await?;
        // Also bound the stream if an S3-compatible server ignores Range.
        let size = compressed_size(&response)?
            .ok_or_else(|| ApiError::storage("check compressed part size"))?
            .min(maximum);
        read_preview(response, size, size).await
    }

    async fn object(
        &self,
        key: BlobKey,
        range: Option<String>,
    ) -> Result<GetObjectOutput, ApiError> {
        self.client
            .get_object()
            .bucket(&self.name)
            .key(object_key(key))
            .set_range(range)
            .send()
            .await
            .map_err(ApiError::storage_cause("read part"))
    }
}

// Open just the current part, even when the package has thousands of entries.
async fn spooled_body(path: PathBuf) -> Result<ByteStream, ApiError> {
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    let file = tokio::task::spawn_blocking(move || super::filesystem::open_spooled(&path))
        .await
        .map_err(ApiError::internal_cause("open part spool"))?
        .map(File::from_std);
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    let file = File::open(path).await;
    ByteStream::read_from()
        .file(file.map_err(ApiError::local_cause("open part spool"))?)
        .build()
        .await
        .map_err(ApiError::local_cause("read part spool"))
}

async fn read_preview(
    response: GetObjectOutput,
    size: u64,
    limit: u64,
) -> Result<Vec<u8>, ApiError> {
    // Only a capacity hint: the read below is capped at `limit`.
    let mut bytes = Vec::with_capacity(usize::try_from(size).unwrap_or_default());
    response
        .body
        .into_async_read()
        .take(limit)
        .read_to_end(&mut bytes)
        .await
        .map_err(ApiError::storage_cause("read preview part"))?;
    if bytes.len() as u64 != size {
        return Err(ApiError::storage("check compressed part size"));
    }
    Ok(bytes)
}

fn compressed_size(response: &GetObjectOutput) -> Result<Option<u64>, ApiError> {
    response
        .content_length()
        .map(u64::try_from)
        .transpose()
        .map_err(|_negative_length| ApiError::storage("check compressed part size"))
}

fn object_key(key: BlobKey) -> String {
    format!("parts/sha256/{key}")
}

#[cfg(test)]
mod tests {
    use super::{GetObjectOutput, compressed_size};
    use crate::library::STORAGE_UNAVAILABLE;

    #[test]
    fn a_reply_with_a_negative_length_is_a_storage_failure_not_an_unbounded_part() {
        let reply = |length| {
            GetObjectOutput::builder()
                .set_content_length(length)
                .build()
        };
        assert_eq!(compressed_size(&reply(Some(-1))), Err(STORAGE_UNAVAILABLE));
        assert_eq!(compressed_size(&reply(Some(7))), Ok(Some(7)));
        assert_eq!(compressed_size(&reply(None)), Ok(None));
    }
}
