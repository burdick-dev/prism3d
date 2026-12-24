use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};

use prism3d_contracts::storage::objects_v1::{OwnerId, StorageError};

use crate::s3::{Bucket, Destination, S3Transport};

use super::store::Binding;

mod vault;

pub use vault::BucketCredentials;
use vault::Vault;

// Each slot can retain one bounded anonymous file until the last reader or
// transfer worker closes it, even if the initiating caller dropped.
const SCRATCH_SLOTS: usize = 4;
const OWNER_SCRATCH_SLOTS: usize = 2;

#[derive(Clone, Default)]
pub(super) struct ScratchPool(Arc<Mutex<HashMap<OwnerId, usize>>>);

impl ScratchPool {
    pub(super) fn charge(&self, owner: OwnerId) -> Result<ScratchCharge, StorageError> {
        let mut active = self.0.lock().map_err(super::writes::uncertain)?;
        if active.values().sum::<usize>() >= SCRATCH_SLOTS {
            return Err(StorageError::Unavailable);
        }
        let count = active.entry(owner).or_default();
        if *count >= OWNER_SCRATCH_SLOTS {
            return Err(StorageError::Unavailable);
        }
        *count += 1;
        Ok(ScratchCharge(self.clone(), owner))
    }
}

pub(super) struct ScratchCharge(ScratchPool, OwnerId);

impl Drop for ScratchCharge {
    fn drop(&mut self) {
        if let Ok(mut active) = self.0.0.lock()
            && let Some(count) = active.get_mut(&self.1)
        {
            *count -= 1;
            if *count == 0 {
                active.remove(&self.1);
            }
        }
    }
}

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
        transport: S3Transport,
    ) -> Result<Self, StorageError> {
        let Ok(maximum) = i64::try_from(maximum_bytes) else {
            return Err(StorageError::Capacity);
        };
        if maximum == 0 {
            return Err(StorageError::Capacity);
        }
        Ok(Self {
            address: Destination::new(endpoint, region, bucket, transport)?,
            maximum,
            custody,
        })
    }

    pub(super) fn fingerprint(&self) -> [u8; 32] {
        self.address.fingerprint()
    }

    pub(super) fn address(&self) -> &Destination {
        &self.address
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
    scratch: ScratchPool,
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
            scratch: ScratchPool::default(),
        }
    }

    pub(super) fn configured(&self, key: &str) -> Result<&ProtectedBucket, StorageError> {
        self.buckets.get(key).ok_or(StorageError::Unavailable)
    }

    pub(super) fn unique_key(
        &self,
        matches: impl Fn(&Destination) -> bool,
    ) -> Result<&str, StorageError> {
        let mut matching = self
            .buckets
            .iter()
            .filter(|(_, bucket)| matches(bucket.address()));
        match (matching.next(), matching.next()) {
            (Some((key, _)), None) => Ok(key),
            _ => Err(StorageError::Conflict),
        }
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
    pub scratch: ScratchPool,
    pub marker: uuid::Uuid,
    pub(super) _custody: Arc<dyn BucketCustody>,
}

#[cfg(test)]
mod tests {
    use uuid::Uuid;

    use super::*;

    #[test]
    fn scratch_reserves_room_for_another_owner_but_never_exceeds_the_global_limit() {
        let pool = ScratchPool::default();
        let [a, b, c] = std::array::from_fn(|_| OwnerId::from(Uuid::new_v4()));
        let first = pool.charge(a).unwrap();
        let _second = pool.charge(a).unwrap();
        assert_eq!(pool.charge(a).err(), Some(StorageError::Unavailable));
        let _third = pool.charge(b).unwrap();
        let _fourth = pool.charge(b).unwrap();
        assert_eq!(pool.charge(c).err(), Some(StorageError::Unavailable));
        drop(first);
        let charge = pool.charge(c).unwrap();
        assert_eq!(pool.charge(a).err(), Some(StorageError::Unavailable));
        drop(charge);
        pool.charge(a).unwrap();
    }
}
