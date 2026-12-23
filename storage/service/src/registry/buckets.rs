use std::collections::BTreeMap;
use std::sync::Arc;

use prism3d_contracts::storage::objects_v1::StorageError;
use tokio::sync::Semaphore;

use crate::s3::{Bucket, Destination};

use super::store::Binding;

mod vault;

pub use vault::BucketCredentials;
use vault::Vault;

// Each slot can retain one bounded anonymous file until the last reader or
// transfer worker closes it, even if the initiating caller dropped.
const SCRATCH_SLOTS: usize = 4;

/// Deployment evidence for one dedicated bucket, not authority to use a
/// different bucket. The deployment must exclude deletion, recreation or
/// endpoint retargeting for the Storage registration's lifetime, including late
/// backend work. The object credentials must not be allowed to change bucket
/// lifecycle or to write outside this dedicated namespace. A marker probe
/// cannot supply this guarantee.
pub trait BucketCustody: Send + Sync {
    /// Refuse use when the deployment cannot establish that exclusion, such as
    /// after a known ambiguous restore.
    ///
    /// # Errors
    ///
    /// Returns an authorization or availability failure without performing S3 I/O.
    fn check(&self) -> Result<(), StorageError>;
}

/// A deployment-approved destination that excludes bucket replacement.
pub struct ProtectedBucket {
    address: Destination,
    maximum: i64,
    custody: Arc<dyn BucketCustody>,
}

impl ProtectedBucket {
    /// Bind a dedicated bucket to an explicit Storage byte budget and deployment
    /// custody provider. Only trusted release composition supplies this proof.
    ///
    /// # Errors
    ///
    /// Rejects invalid addresses and a zero or unrepresentable byte budget.
    pub fn new(
        endpoint: &str,
        region: &str,
        bucket: &str,
        maximum_bytes: u64,
        custody: Arc<dyn BucketCustody>,
    ) -> Result<Self, StorageError> {
        let Ok(maximum) = i64::try_from(maximum_bytes) else {
            return Err(StorageError::Capacity);
        };
        if maximum == 0 {
            return Err(StorageError::Capacity);
        }
        Ok(Self {
            address: Destination::new(endpoint, region, bucket)?,
            maximum,
            custody,
        })
    }

    pub(super) fn fingerprint(&self) -> [u8; 32] {
        self.address.fingerprint()
    }

    pub(super) fn bind(
        &self,
        binding: &Binding,
        credentials: &BucketCredentials,
    ) -> Result<Bucket, StorageError> {
        let expected = binding
            .bucket_binding
            .as_deref()
            .ok_or(StorageError::Conflict)?;
        if self.fingerprint() != expected {
            return Err(StorageError::WrongRoot);
        }
        self.custody.check()?;
        let (access, secret) = credentials.pair();
        Ok(Bucket::new(&self.address, access, secret, binding.marker))
    }
}

/// Optional S3 deployment configuration. Never falls back to environment
/// credentials or to the current default destination.
pub struct S3Deployment {
    buckets: BTreeMap<String, ProtectedBucket>,
    vault: Vault,
    pub(super) scratch: Arc<Semaphore>,
}

impl S3Deployment {
    /// Supply an external deployment key and the already protected buckets.
    #[must_use]
    pub fn new(deployment_key: [u8; 32], buckets: BTreeMap<String, ProtectedBucket>) -> Self {
        Self {
            buckets,
            vault: Vault::new(deployment_key),
            // A bounded verified copy stays charged until the worker/stream
            // closes it, not just until open_range returns.
            scratch: Arc::new(Semaphore::new(SCRATCH_SLOTS)),
        }
    }

    pub(super) fn configured(&self, key: &str) -> Result<&ProtectedBucket, StorageError> {
        self.buckets.get(key).ok_or(StorageError::Unavailable)
    }

    pub(super) fn seal(
        &self,
        binding: &Binding,
        credentials: &BucketCredentials,
    ) -> Result<Vec<u8>, StorageError> {
        self.vault.seal(binding, credentials)
    }

    pub(super) async fn open(&self, binding: &Binding) -> Result<RemoteBucket, StorageError> {
        if !binding.bucket_ready {
            return Err(StorageError::Uncertain);
        }
        let configured = self.configured(&binding.root_key)?;
        let credentials = self.vault.open(binding)?;
        let bucket = configured.bind(binding, &credentials)?;
        bucket.verify().await?;
        Ok(RemoteBucket {
            bucket,
            maximum: configured.maximum,
            scratch: self.scratch.clone(),
            marker: binding.marker,
            _custody: configured.custody.clone(),
        })
    }
}

pub(super) struct RemoteBucket {
    pub bucket: Bucket,
    pub maximum: i64,
    pub scratch: Arc<Semaphore>,
    pub marker: uuid::Uuid,
    _custody: Arc<dyn BucketCustody>,
}
