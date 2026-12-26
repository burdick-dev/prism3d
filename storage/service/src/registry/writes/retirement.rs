//! A transfer has two physical versions but only one owner publication.
//! Retiring the old placement must not release that logical reference.

use std::ops::Deref;

use prism3d_contracts::storage::objects_v1::{
    LocationId, ObjectId, OwnerGrant, OwnerId, ReleaseId, StorageError, WriteId,
};
use uuid::Uuid;

use super::{LocalObjects, TransferRequest, file, saved_stamp, uncertain};
use crate::registry::LocalRegistry;
use crate::registry::store::{Reclaim, Transfer};

/// Explicit owner intent for one physical placement, never a policy action.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TierRetirement {
    /// Retire the superseded local file after a durable, verified switch.
    Source,
    /// Retire the final local backing only after the exact owner release.
    Backing(ReleaseId),
}

/// Evidence to reconcile independently under an installation-wide fence.
/// Neither a switch receipt nor the possession of these IDs grants authority.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TierReclaimTarget {
    pub lineage: Uuid,
    pub owner: OwnerId,
    pub request: TransferRequest,
    pub source_write: WriteId,
    pub source: LocationId,
    pub destination: LocationId,
    pub backing: ObjectId,
    pub part: TierRetirement,
}

impl<R: Deref<Target = LocalRegistry>> LocalObjects<R> {
    async fn retirement_target(
        &self,
        owner: OwnerId,
        request: TransferRequest,
        part: TierRetirement,
    ) -> Result<(TierReclaimTarget, Transfer), StorageError> {
        let transfer = self.transfer(owner, request).await?;
        transfer.retiring(part)?;
        let target = TierReclaimTarget {
            lineage: self.registry.store.lineage().await.map_err(uncertain)?,
            owner,
            request,
            source_write: transfer.source.id(),
            source: transfer.source.location(),
            destination: transfer.copy.location(),
            backing: transfer.copy.object(),
            part,
        };
        Ok((target, transfer))
    }

    /// Reclaim one local placement of a switched independent version.
    /// Repeat with the identical request and part after a lost reply. Keep
    /// both write receipts, including after the last file is gone.
    ///
    /// # Errors
    /// Refuses missing or inconsistent evidence, active protections,
    /// unavailable replacements and attempted removal of a bucket object.
    pub async fn reclaim_tier_local(
        &self,
        grant: &OwnerGrant,
        request: TransferRequest,
        part: TierRetirement,
    ) -> Result<(), StorageError> {
        let owner = self.access.authorize(grant)?;
        let registry = &self.registry;
        let coordinator = registry.reclaim.as_ref().ok_or(StorageError::Uncertain)?;
        let (target, receipt) = self.retirement_target(owner, request, part).await?;
        let fence = coordinator.fence_tier(target).await?;
        let (current, mut transfer) = self.retirement_target(owner, request, part).await?;
        if fence.target() != target || current != target || transfer != receipt {
            return Err(StorageError::Uncertain);
        }
        let (write, state) = transfer.retiring(part)?;
        if state == Reclaim::Removed {
            return Ok(());
        }
        // Reopen and hash the actual replacement, not the current default.
        // Keep its descriptor (or verified remote spool) through the unlink,
        // including if the caller drops the future during blocking I/O.
        let replacement = if part == TierRetirement::Source {
            let copy = &transfer.copy;
            Some(
                self.destination(owner, copy.location())
                    .await?
                    .verified_copy(copy.reference()?, saved_stamp(copy)?)
                    .await?,
            )
        } else {
            None
        };
        let removal = registry.prepare_removal(write, state).await?;
        registry
            .store
            .begin_retirement(&mut transfer, request, part)
            .await?;
        let _protection = file::blocking(move || {
            removal.remove()?;
            Ok((fence, replacement))
        })
        .await?;
        registry
            .store
            .finish_retirement(&transfer, request, part)
            .await
    }
}
