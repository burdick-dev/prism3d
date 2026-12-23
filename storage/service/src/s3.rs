//! Transport for fresh, dedicated buckets. A marker detects a configuration mismatch or
//! a missing namespace; it does not exclude bucket replacement or outside mutation.

mod destination;
#[cfg(test)]
mod tests;
pub(crate) mod workspace;

use std::fmt;
use std::fs::File as StdFile;
use std::io::SeekFrom;
use std::time::Duration;

use aws_sdk_s3::Client;
use aws_sdk_s3::config::interceptors::BeforeDeserializationInterceptorContextRef;
use aws_sdk_s3::config::retry::RetryConfig;
use aws_sdk_s3::config::timeout::TimeoutConfig;
use aws_sdk_s3::config::{
    BehaviorVersion, ConfigBag, Credentials, Intercept, Region, RequestChecksumCalculation,
    ResponseChecksumValidation, RuntimeComponents,
};
use aws_sdk_s3::error::BoxError;
use aws_sdk_s3::operation::get_object::GetObjectOutput;
use aws_sdk_s3::primitives::{ByteStream, Length};
use aws_smithy_http_client::tls::{Provider, rustls_provider::CryptoMode};
use prism3d_contracts::storage::objects_v1::{ObjectId, StorageError};
use rustix::io::Errno;
use tokio::fs::File;
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};
use tracing::instrument::WithSubscriber;
use uuid::Uuid;

pub(crate) use destination::Destination;
pub use destination::S3Transport;

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum PutFailure {
    BeforePut(StorageError),
    AfterAttempt(StorageError),
}

const MARKER_KEY: &str = ".prism3d-storage-v1";
// The marker is a canonical hyphenated UUID, without a trailing newline.
const MARKER_BYTES: u32 = 36;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const TRANSFER_TIMEOUT: Duration = Duration::from_secs(60);
const MIB: u64 = 1024 * 1024;
const MAX_SINGLE_PUT_BYTES: u64 = 5 * 1024 * MIB;

pub(crate) fn checked_put_length(bytes: u64) -> Result<i64, StorageError> {
    if bytes > MAX_SINGLE_PUT_BYTES {
        return Err(StorageError::Capacity);
    }
    i64::try_from(bytes).map_err(|_| StorageError::Capacity)
}

fn transfer_timeout(bytes: u64) -> Duration {
    // Keep a finite deadline and let a large transfer finish over a slower link.
    TRANSFER_TIMEOUT + Duration::from_secs(bytes.min(MAX_SINGLE_PUT_BYTES) / MIB)
}

fn request_timeout(bytes: u64) -> TimeoutConfig {
    TimeoutConfig::builder()
        .connect_timeout(CONNECT_TIMEOUT)
        .operation_timeout(transfer_timeout(bytes))
        .build()
}

/// Short-lived transport for exactly one configured bucket and registered namespace.
#[derive(Clone)]
pub(crate) struct Bucket {
    client: Client,
    name: String,
    marker: Uuid,
}

impl fmt::Debug for Bucket {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Bucket").finish_non_exhaustive()
    }
}

impl Bucket {
    /// Bind explicit credentials to this destination; never look up ambient credentials.
    pub(crate) fn new(destination: &Destination, access: &str, secret: &str, marker: Uuid) -> Self {
        // Use the AWS SDK's Hyper/TLS connector without its ambient proxy discovery.
        // Hyper does not follow HTTP redirects.
        let http = aws_smithy_http_client::Builder::new()
            .tls_provider(Provider::Rustls(CryptoMode::AwsLc))
            .build_https();
        let config = aws_sdk_s3::Config::builder()
            .behavior_version(BehaviorVersion::latest())
            .http_client(http)
            .region(Region::new(destination.region().to_owned()))
            .credentials_provider(Credentials::new(access, secret, None, None, "prism3d"))
            .endpoint_url(destination.endpoint())
            .force_path_style(true)
            .retry_config(RetryConfig::disabled())
            .timeout_config(request_timeout(0))
            // The caller verifies the spool digest; compatible servers may not accept SDK trailers.
            .request_checksum_calculation(RequestChecksumCalculation::WhenRequired)
            .response_checksum_validation(ResponseChecksumValidation::WhenRequired)
            .interceptor(FullResponse)
            .build();
        Self {
            client: Client::from_conf(config),
            name: destination.bucket().into(),
            marker,
        }
    }

    /// Install the marker without replacing or adopting an existing namespace.
    ///
    /// Deployment must supply a fresh, dedicated bucket and keep other writers and bucket
    /// replacement excluded throughout use. Listing is an extra check, not that exclusion.
    ///
    /// # Errors
    ///
    /// `Conflict` for a nonempty bucket or a known conditional rejection, `Unavailable`
    /// if emptiness cannot be checked, and `Uncertain` if installation cannot be confirmed.
    pub(crate) async fn enroll(&self) -> Result<(), PutFailure> {
        let Ok(listing) = self
            .client
            .list_objects_v2()
            .bucket(&self.name)
            .max_keys(1)
            .send()
            .with_subscriber(tracing::Dispatch::none())
            .await
        else {
            return Err(PutFailure::BeforePut(StorageError::Unavailable));
        };
        if !listing.contents().is_empty() || listing.key_count().is_some_and(|count| count > 0) {
            return Err(PutFailure::BeforePut(StorageError::Conflict));
        }
        if listing.is_truncated() != Some(false) || listing.key_count() != Some(0) {
            return Err(PutFailure::BeforePut(StorageError::Unavailable));
        }
        let marker = self.marker.hyphenated().to_string();
        self.put_new(MARKER_KEY, MARKER_BYTES.into(), marker.into_bytes().into())
            .await
            .map_err(PutFailure::AfterAttempt)?;
        self.confirm_put().await.map_err(PutFailure::AfterAttempt)
    }

    /// Verify the exact canonical UUID bytes of the marker, without fallback or initialization.
    ///
    /// # Errors
    ///
    /// Returns `WrongRoot` for known absence or different marker bytes, `Unavailable`
    /// if the bucket or marker cannot be checked.
    pub(crate) async fn verify(&self) -> Result<(), StorageError> {
        let response = self
            .fetch(MARKER_KEY)
            .await?
            .ok_or(StorageError::WrongRoot)?;
        if !has_exact_length(&response, MARKER_BYTES.into()) {
            return Err(StorageError::WrongRoot);
        }
        let mut bytes = Vec::new();
        let mut input = response
            .body
            .into_async_read()
            .take(u64::from(MARKER_BYTES) + 1);
        let Ok(result) =
            tokio::time::timeout(TRANSFER_TIMEOUT, input.read_to_end(&mut bytes)).await
        else {
            return Err(StorageError::Unavailable);
        };
        result.map_err(unavailable_io)?;
        let mut expected = Uuid::encode_buffer();
        let expected = self
            .marker
            .hyphenated()
            .encode_lower(&mut expected)
            .as_bytes();
        if bytes != expected {
            return Err(StorageError::WrongRoot);
        }
        Ok(())
    }

    /// Upload a private, stable, exact-length regular file as a new candidate.
    ///
    /// # Errors
    ///
    /// Returns `Capacity` above the single PUT maximum, `Unverified` for an
    /// incorrect local length, `Conflict` for known conditional rejection,
    /// destination errors before PUT, and `Uncertain` if PUT or its post-write
    /// destination check cannot be confirmed.
    pub(crate) async fn put(
        &self,
        object: ObjectId,
        input: StdFile,
        size: u64,
    ) -> Result<(), PutFailure> {
        let length = checked_put_length(size).map_err(PutFailure::BeforePut)?;
        let mut file = File::from_std(input);
        let metadata = file.metadata().await.map_err(before_put_io)?;
        if !metadata.is_file() || metadata.len() != size {
            return Err(PutFailure::BeforePut(StorageError::Unverified));
        }
        file.seek(SeekFrom::Start(0)).await.map_err(before_put_io)?;
        let Ok(body) = ByteStream::read_from()
            .file(file)
            .length(Length::Exact(size))
            .build()
            .await
        else {
            return Err(PutFailure::BeforePut(StorageError::Unavailable));
        };
        self.verify().await.map_err(PutFailure::BeforePut)?;
        self.put_new(&self.object_key(object), length, body)
            .await
            .map_err(PutFailure::AfterAttempt)?;
        self.confirm_put().await.map_err(PutFailure::AfterAttempt)
    }

    /// Download the whole candidate into an exclusive private output spool.
    ///
    /// The caller must discard the spool on any error and verify its digest before use.
    /// On success the spool contains exactly `size` bytes and its cursor is at EOF.
    ///
    /// # Errors
    ///
    /// `Missing` is reported only under a verified marker before and after lookup;
    /// `Unverified` reports an inconsistent length and `Unavailable` inconclusive I/O.
    /// Marker mismatches return `WrongRoot`.
    pub(crate) async fn get(
        &self,
        object: ObjectId,
        size: u64,
        output: &mut File,
    ) -> Result<(), StorageError> {
        self.verify().await?;
        let result = match self.fetch(&self.object_key(object)).await? {
            Some(response) => {
                tokio::time::timeout(transfer_timeout(size), copy_exact(response, size, output))
                    .await
                    .unwrap_or(Err(StorageError::Unavailable))
            }
            None => Err(StorageError::Missing),
        };
        // Recheck before reporting success or evidence about bytes at this destination.
        self.verify().await?;
        result
    }

    fn object_key(&self, object: ObjectId) -> String {
        format!("objects/{}/{}", self.marker, Uuid::from(object))
    }

    async fn confirm_put(&self) -> Result<(), StorageError> {
        if let Err(error) = self.verify().await {
            tracing::warn!(%error, "cannot confirm S3 destination after upload");
            return Err(StorageError::Uncertain);
        }
        Ok(())
    }

    async fn put_new(&self, key: &str, length: i64, body: ByteStream) -> Result<(), StorageError> {
        let result = self
            .client
            .put_object()
            .bucket(&self.name)
            .key(key)
            .if_none_match("*")
            .content_length(length)
            .body(body)
            .customize()
            .config_override(
                aws_sdk_s3::Config::builder()
                    .timeout_config(request_timeout(length.unsigned_abs())),
            )
            .send()
            .with_subscriber(tracing::Dispatch::none())
            .await;
        match result {
            Ok(_) => Ok(()),
            Err(error)
                if error
                    .raw_response()
                    .is_some_and(|r| r.status().as_u16() == 412) =>
            {
                Err(StorageError::Conflict)
            }
            // Do not read back a failed PUT and infer that our attempt succeeded.
            Err(_) => Err(StorageError::Uncertain),
        }
    }

    async fn fetch(&self, key: &str) -> Result<Option<GetObjectOutput>, StorageError> {
        // Do not export SDK errors or enable SDK traces: service errors and signing
        // diagnostics are not safe sources of user-facing information.
        let result = self
            .client
            .get_object()
            .bucket(&self.name)
            .key(key)
            .send()
            .with_subscriber(tracing::Dispatch::none())
            .await;
        match result {
            Ok(response) => Ok(Some(response)),
            Err(error)
                if error
                    .raw_response()
                    .is_some_and(|response| response.status().as_u16() == 404)
                    && error.as_service_error().is_some_and(|e| e.is_no_such_key()) =>
            {
                Ok(None)
            }
            Err(_) => Err(StorageError::Unavailable),
        }
    }
}

fn has_exact_length(response: &GetObjectOutput, size: u64) -> bool {
    response.content_range().is_none()
        && response
            .content_length()
            .and_then(|n| u64::try_from(n).ok())
            == Some(size)
}

async fn copy_exact(
    response: GetObjectOutput,
    size: u64,
    output: &mut File,
) -> Result<(), StorageError> {
    if !has_exact_length(&response, size) {
        return Err(StorageError::Unverified);
    }
    // Do not truncate away the scratch space reserved for this copy.
    output.seek(SeekFrom::Start(0)).await.map_err(spool_io)?;
    let mut input = response.body.into_async_read().take(size);
    let count = tokio::io::copy(&mut input, output)
        .await
        .map_err(spool_io)?;
    let mut extra = [0];
    if count != size
        || input
            .into_inner()
            .read(&mut extra)
            .await
            .map_err(unavailable_io)?
            != 0
    {
        return Err(StorageError::Unverified);
    }
    output.flush().await.map_err(spool_io)?;
    output.set_len(size).await.map_err(spool_io)
}

pub(crate) fn spool_io(error: std::io::Error) -> StorageError {
    match Errno::from_io_error(&error) {
        Some(Errno::NOSPC | Errno::DQUOT | Errno::FBIG) => StorageError::Capacity,
        _ => unavailable_io(error),
    }
}

fn unavailable_io(error: std::io::Error) -> StorageError {
    // SDK body errors may contain remote details; only retain the I/O class.
    tracing::warn!(kind = ?error.kind(), "S3 spool I/O unavailable");
    StorageError::Unavailable
}

fn before_put_io(error: std::io::Error) -> PutFailure {
    PutFailure::BeforePut(unavailable_io(error))
}

/// These three S3 operations prescribe HTTP 200. A partial or alternate success
/// response must not be accepted as an acknowledgement or a whole object.
#[derive(Debug)]
struct FullResponse;

impl Intercept for FullResponse {
    fn name(&self) -> &'static str {
        "StorageFullS3Response"
    }

    fn read_before_deserialization(
        &self,
        context: &BeforeDeserializationInterceptorContextRef<'_>,
        _: &RuntimeComponents,
        _: &mut ConfigBag,
    ) -> Result<(), BoxError> {
        require_full_response(context.response().status().as_u16())
    }
}

fn require_full_response(status: u16) -> Result<(), BoxError> {
    if (201..300).contains(&status) {
        return Err("unexpected success status for Storage S3 operation".into());
    }
    Ok(())
}
