//! A snapshot grant can read only a verified pin. Never mint an ordinary
//! owner grant or resolve a historical pin via the current live publication.

use std::sync::Arc;

use prism3d_contracts::snapshots_v1::{
    Grant, History, ManagedVersion, ObjectPin, Operation, PinRequest, ScopeAccess, SnapshotBytes,
    SnapshotError, SnapshotKey, SnapshotStorage, StoragePins, StorageScope, VERSION,
};
use prism3d_contracts::storage::objects_v1::{ByteStream, ObjectRef};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use super::reader::RangeReader;
use crate::registry::LocalRegistry;
use crate::registry::store::snapshots::{Pin, Point, State};

/// Only the coordinator holding the original recovery point may establish
/// pins. On restart, a missing journal must never select a newer placement.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PinMode {
    /// Only while the original capture fence is held.
    Capture,
    /// Verify existing, sealed evidence. Never fill gaps from live data.
    Reconcile,
}

/// Evidence supplied by trusted composition, independent of the database
/// being checked. The guard excludes revocation and restore for the operation.
pub struct SnapshotPermit<G> {
    pub history: History,
    pub lineage: Uuid,
    pub mode: PinMode,
    pub guard: G,
}

/// Trusted installation history and continuing authorization, not a workshop
/// Admin role. A matching catalog ID alone cannot establish this protection.
pub trait SnapshotCustody: Send + Sync {
    type Guard: Send;

    /// Fence the exact action, including each read of an admitted stream.
    /// Only return `Capture` during the original coordinated cut.
    ///
    /// # Errors
    /// Refuse revoked authority, divergent timelines or incomplete evidence.
    fn hold(&self, scope: &StorageScope) -> Result<SnapshotPermit<Self::Guard>, SnapshotError>;
}

/// Storage's private v1 snapshot port, distinct from location administration
/// and from the owning module's ordinary read and release capabilities.
pub struct SnapshotPort<C> {
    registry: Arc<LocalRegistry>,
    access: ScopeAccess<StorageScope>,
    custody: Arc<C>,
}

impl LocalRegistry {
    /// Bind a fresh verification audience and independent installation fence.
    #[must_use]
    pub fn snapshots<C: SnapshotCustody>(
        self: &Arc<Self>,
        access: ScopeAccess<StorageScope>,
        custody: Arc<C>,
    ) -> SnapshotPort<C> {
        SnapshotPort {
            registry: self.clone(),
            access,
            custody,
        }
    }
}

struct Stream<C> {
    point: Point,
    scope: StorageScope,
    custody: Arc<C>,
    reader: RangeReader,
}

impl<C: SnapshotCustody> SnapshotBytes for Stream<C> {
    fn read<'a>(&'a mut self, buffer: &'a mut [u8]) -> Operation<'a, usize> {
        Box::pin(async move {
            let permit = self.custody.hold(&self.scope)?;
            self.point.key.check_history(permit.history)?;
            if permit.lineage != self.point.lineage {
                return Err(SnapshotError::Diverged);
            }
            if buffer.is_empty() {
                return Err(SnapshotError::Conflict);
            }
            Ok(self.reader.read(buffer).await?)
        })
    }
}

// Fixed-width fields and canonical ordering make an exact retry independent
// of the order in which owners supplied their inventories.
fn selection(versions: &[ManagedVersion]) -> [u8; 32] {
    let mut hash = Sha256::new();
    hash.update(VERSION.to_be_bytes());
    for version in versions {
        hash.update(Uuid::from(version.owner).as_bytes());
        hash.update(Uuid::from(version.reference.object).as_bytes());
        hash.update(version.reference.content.bytes.to_be_bytes());
        hash.update(version.reference.content.sha256);
    }
    hash.finalize().into()
}

impl Pin {
    fn descriptor(&self, version: ManagedVersion) -> Result<ObjectPin, SnapshotError> {
        if self.owner_id != Uuid::from(version.owner)
            || self.object_id != Uuid::from(version.reference.object)
            || u64::try_from(self.bytes) != Ok(version.reference.content.bytes)
            || self.sha256 != version.reference.content.sha256
        {
            return Err(SnapshotError::Unverified);
        }
        Ok(ObjectPin {
            version,
            location: self.location_id.into(),
        })
    }
}

impl<C: SnapshotCustody> SnapshotPort<C> {
    async fn admit(
        &self,
        grant: &Grant<StorageScope>,
        scope: &StorageScope,
        key: SnapshotKey,
    ) -> Result<(Point, SnapshotPermit<C::Guard>), SnapshotError> {
        self.access.authorize(grant, scope)?;
        let permit = self.custody.hold(scope)?;
        key.check_history(permit.history)?;
        let lineage = self
            .registry
            .store
            .lineage()
            .await
            .map_err(super::uncertain)?;
        if permit.lineage != lineage {
            return Err(SnapshotError::Diverged);
        }
        Ok((Point { key, lineage }, permit))
    }

    async fn verified(&self, pin: ObjectPin, row: &Pin) -> Result<RangeReader, SnapshotError> {
        let owner = pin.version.owner;
        let reference = ObjectRef {
            object: row.physical_id.into(),
            content: pin.version.reference.content,
        };
        let stamp = row
            .stamp
            .as_slice()
            .try_into()
            .map_err(|_size| SnapshotError::Unverified)?;
        let candidate = self
            .registry
            .destination(owner, pin.location)
            .await?
            .verified_copy(reference, stamp)
            .await?;
        Ok(RangeReader::verified(
            &self.registry.readers,
            owner,
            reference.object,
            candidate,
        )?)
    }

    async fn protect(
        &self,
        point: Point,
        request: &PinRequest,
        mode: PinMode,
    ) -> Result<StoragePins, SnapshotError> {
        let mut versions: Vec<_> = request.versions().collect();
        versions.sort_unstable_by_key(|v| (Uuid::from(v.owner), Uuid::from(v.reference.object)));
        let digest = selection(&versions);
        let store = &self.registry.store;
        if mode == PinMode::Capture && store.claim_snapshot(point, &digest).await? {
            store.protect(point, &versions).await?;
        }
        let state = match store.snapshot_state(point, Some(&digest)).await {
            Err(SnapshotError::Missing) if mode == PinMode::Reconcile => {
                return Err(SnapshotError::Uncertain);
            }
            result => result?,
        };
        match state {
            State::Claimed => return Err(SnapshotError::Uncertain),
            State::Released => return Err(SnapshotError::Released),
            State::Protected if mode == PinMode::Reconcile => return Err(SnapshotError::NotReady),
            State::Protected | State::Ready => (),
        }
        let rows = store.snapshot_pins(point).await?;
        if rows.len() != versions.len() {
            return Err(SnapshotError::Uncertain);
        }
        let mut objects = Vec::with_capacity(rows.len());
        for (version, row) in versions.into_iter().zip(rows) {
            let pin = row.descriptor(version)?;
            // Only one checked descriptor or bounded S3 scratch file at a time.
            self.verified(pin, &row).await?;
            objects.push(pin);
        }
        if state == State::Protected {
            store.ready_snapshot(point).await?;
        }
        self.require_ready(point).await?;
        Ok(StoragePins {
            key: point.key,
            objects,
        })
    }

    async fn require_ready(&self, point: Point) -> Result<(), SnapshotError> {
        match self.registry.store.snapshot_state(point, None).await? {
            State::Ready => Ok(()),
            State::Released => Err(SnapshotError::Released),
            State::Claimed | State::Protected => Err(SnapshotError::NotReady),
        }
    }
}

impl<C: SnapshotCustody + 'static> SnapshotStorage for SnapshotPort<C> {
    fn pin<'a>(
        &'a self,
        grant: &'a Grant<StorageScope>,
        request: &'a PinRequest,
    ) -> Operation<'a, StoragePins> {
        Box::pin(async move {
            let scope = StorageScope::Pin(request.clone());
            let (point, permit) = self.admit(grant, &scope, request.key()).await?;
            self.protect(point, request, permit.mode).await
        })
    }

    fn open_object<'a>(
        &'a self,
        grant: &'a Grant<StorageScope>,
        key: SnapshotKey,
        pin: ObjectPin,
    ) -> Operation<'a, Box<dyn SnapshotBytes>> {
        Box::pin(async move {
            let scope = StorageScope::Open { key, pin };
            let (point, _permit) = self.admit(grant, &scope, key).await?;
            self.require_ready(point).await?;
            let store = &self.registry.store;
            let row = store.readable_pin(point, pin.version).await?;
            if row.descriptor(pin.version)? != pin {
                return Err(SnapshotError::Missing);
            }
            let reader = self.verified(pin, &row).await?;
            // Linearize admission with the reader's actual file lease held.
            if store.readable_pin(point, pin.version).await? != row {
                return Err(SnapshotError::Uncertain);
            }
            Ok(Box::new(Stream {
                point,
                scope,
                custody: self.custody.clone(),
                reader,
            }) as Box<dyn SnapshotBytes>)
        })
    }

    fn release<'a>(
        &'a self,
        grant: &'a Grant<StorageScope>,
        key: SnapshotKey,
    ) -> Operation<'a, ()> {
        Box::pin(async move {
            let (point, _permit) = self.admit(grant, &StorageScope::Release(key), key).await?;
            self.registry.store.release_snapshot(point).await
        })
    }
}
