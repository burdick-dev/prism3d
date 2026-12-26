//! Physical removal is separate from the v1 owner's logical release.

use std::ops::Deref;

use prism3d_contracts::storage::objects_v1::{
    LocationId, Operation, OwnerGrant, OwnerId, ReleaseId, ReleaseRequest, StorageError, WriteId,
};
use uuid::Uuid;

use super::{LocalObjects, TierReclaimTarget, file, saved_stamp, uncertain};
use crate::registry::store::{Reclaim, Store, Write};
use crate::registry::{LocalRegistry, destination_error};

/// Exact journal entries to reconcile, not authority to delete. The lineage
/// identifies the installation, not proof that its stores were restored together.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ReclaimTarget {
    pub lineage: Uuid,
    pub owner: OwnerId,
    pub location: LocationId,
    pub write: WriteId,
    pub release: ReleaseRequest,
}

async fn journal(
    store: &Store,
    owner: OwnerId,
    id: ReleaseId,
) -> Result<(ReclaimTarget, Write), StorageError> {
    let write = store
        .release_receipt(owner, id)
        .await?
        .ok_or(StorageError::Uncertain)?;
    let target = ReclaimTarget {
        lineage: store.lineage().await.map_err(uncertain)?,
        owner,
        location: write.location(),
        write: write.id(),
        release: ReleaseRequest {
            id,
            reference: write.reference()?,
        },
    };
    Ok((target, write))
}

/// Exclusive protection for this exact release. Must outlive cancellation:
/// the filesystem worker owns it until the last destructive operation finishes.
pub trait ReclaimFence<T = ReclaimTarget>: Send {
    /// Return the binding actually fenced, not an unchecked caller selection.
    fn target(&self) -> T;
}

/// Trusted installation coordination, never an owner or Admin input.
///
/// Before granting a fence, independently reconcile both histories, the
/// committed last unlink, all aliases, holds, writes, transfers and snapshot
/// pins. Exclude new uses, competing cleanup and restore until the guard drops.
/// A crash must not allow a released version to acquire new protections.
/// Return `Conflict` for a protected version and `Uncertain` for missing
/// owners, incomplete evidence or divergent histories. Never infer agreement
/// from a matching lineage, object ID, digest or release receipt alone.
pub trait ReclaimCoordinator: Send + Sync {
    /// Acquire fresh protection even when resuming an interrupted removal.
    fn fence(&self, target: ReclaimTarget) -> Operation<'_, Box<dyn ReclaimFence>>;

    /// An ordinary release fence never covers a transfer. Independently
    /// prove the owner's committed handoff, the authoritative backing, and
    /// the absence of protections on the selected physical version. For the
    /// backing also require the committed final unlink and exact release.
    /// Exclude competing retirement of either version until the guard drops.
    fn fence_tier(
        &self,
        _: TierReclaimTarget,
    ) -> Operation<'_, Box<dyn ReclaimFence<TierReclaimTarget>>> {
        Box::pin(async { Err(StorageError::Uncertain) })
    }
}

impl LocalRegistry {
    /// Enable explicit local reclamation only in a release that can provide
    /// complete, independently verified installation-wide protection.
    #[must_use]
    pub fn with_reclaim_coordinator(mut self, coordinator: Box<dyn ReclaimCoordinator>) -> Self {
        self.reclaim = Some(coordinator);
        self
    }

    pub(super) async fn prepare_removal(
        &self,
        write: &Write,
        state: Reclaim,
    ) -> Result<file::Removal, StorageError> {
        let binding = self
            .store
            .binding(write.location())
            .await
            .map_err(uncertain)?;
        if binding.bucket_binding.is_some() {
            return Err(StorageError::Uncertain);
        }
        let root = self.open_local(&binding).await.map_err(destination_error)?;
        let stamp = saved_stamp(write)?;
        let reference = write.reference()?;
        file::blocking(move || file::Removal::open(root, reference, stamp, state)).await
    }
}

impl<R: Deref<Target = LocalRegistry>> LocalObjects<R> {
    /// Remove one released local version. No automatic scan, fallback or S3
    /// delete. A successful retry never credits the location a second time.
    ///
    /// # Errors
    /// Refuses foreign grants, unmatched releases, protected or uncertain
    /// histories, unverified destinations, aliases and active readers.
    pub async fn reclaim_local(
        &self,
        grant: &OwnerGrant,
        release: ReleaseRequest,
    ) -> Result<(), StorageError> {
        let owner = self.access.authorize(grant)?;
        let registry = &self.registry;
        let coordinator = registry.reclaim.as_ref().ok_or(StorageError::Uncertain)?;
        let store = &registry.store;
        let (target, receipt) = journal(store, owner, release.id).await?;
        if target.release != release {
            return Err(StorageError::Conflict);
        }
        let fence = coordinator.fence(target).await?;
        // Acquisition can race a restore. Only trust the current journal
        // under the fence, never the observation used to request it.
        let (current, write) = journal(store, owner, release.id).await?;
        if fence.target() != target
            || current != target
            || write.stamp != receipt.stamp
            || write.reclaim != receipt.reclaim
        {
            return Err(StorageError::Uncertain);
        }
        if write.reclaim == Reclaim::Removed {
            return Ok(());
        }
        let removal = registry.prepare_removal(&write, write.reclaim).await?;
        store.begin_removal(&write).await?;
        let _fence = file::blocking(move || {
            removal.remove()?;
            Ok(fence)
        })
        .await?;
        store.finish_removal(&write).await
    }
}
