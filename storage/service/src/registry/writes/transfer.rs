//! Owner-requested placement of an independent, finalized version.
//! Only an explicit switch changes the backing of the original publication.

use std::ops::Deref;
use std::time::{SystemTime, UNIX_EPOCH};

use prism3d_contracts::storage::objects_v1::{
    ByteRange, LocationId, ObjectRef, OwnerGrant, OwnerId, StorageError, WriteId, WriteRequest,
};

use super::{LocalObjects, Reservation, State, TierPreview, TierUnit, saved_stamp};
use crate::registry::store::Transfer;
use crate::registry::{LocalRegistry, PolicyAssignment};

/// The owner journals this exact intent before asking Storage to copy.
/// `id` is a fresh operation ID in the owner's write namespace. Never use
/// this path for active captures or individual members of a collection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TransferRequest {
    pub id: WriteId,
    pub assignment: PolicyAssignment,
    pub reference: ObjectRef,
    pub finalized_at: SystemTime,
}

impl TransferRequest {
    pub(in crate::registry) fn finalized_ns(self) -> Result<i64, StorageError> {
        let Ok(elapsed) = self.finalized_at.duration_since(UNIX_EPOCH) else {
            return Err(StorageError::Conflict);
        };
        let Ok(nanos) = i64::try_from(elapsed.as_nanos()) else {
            return Err(StorageError::Conflict);
        };
        Ok(nanos)
    }
}

/// Last confirmed progress, not a live binding or permission to switch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransferStatus {
    Reserved,
    Staged,
    Verified,
    Switched,
}

fn progress(transfer: &Transfer) -> Result<TransferStatus, StorageError> {
    if transfer.switched() {
        return Ok(TransferStatus::Switched);
    }
    match transfer.copy.state {
        State::Reserved => Ok(TransferStatus::Reserved),
        State::Staging => Err(StorageError::Uncertain),
        State::Staged => Ok(TransferStatus::Staged),
        State::Verified => Ok(TransferStatus::Verified),
    }
}

impl<R: Deref<Target = LocalRegistry>> LocalObjects<R> {
    /// Admit a due transfer and debit the destination once. `None` means
    /// there is no applicable rule. Exact retries report historical progress
    /// without applying a new capacity test against their own reservation.
    ///
    /// # Errors
    /// Rejects foreign grants, changed requests, stale selections, blocked
    /// tiers and competing transfers. An unresolved stage is `Uncertain`.
    pub async fn reserve_transfer(
        &self,
        grant: &OwnerGrant,
        request: TransferRequest,
        now: SystemTime,
    ) -> Result<Option<TransferStatus>, StorageError> {
        let owner = self.access.authorize(grant)?;
        let store = &self.registry.store;
        if let Some(transfer) = store.transfer(owner, request).await? {
            return progress(&transfer).map(Some);
        }
        let policy = self.resolve_policy(grant, request.assignment).await?;
        let unit = TierUnit::Finalized {
            reference: request.reference,
            finalized_at: request.finalized_at,
        };
        let destination = match self.preview_tiering(grant, policy, unit, now).await? {
            TierPreview::Stay => return Ok(None),
            // A peer can commit this exact request after the first lookup.
            // In particular its reservation can consume the last free bytes.
            TierPreview::Blocked { reason, .. } => {
                return match store.transfer(owner, request).await? {
                    Some(transfer) => progress(&transfer).map(Some),
                    None => Err(reason),
                };
            }
            TierPreview::WouldMove { destination, .. } => destination,
        };
        let target = WriteRequest {
            id: request.id,
            content: request.reference.content,
            location: destination,
        };
        let Ok(bytes) = i64::try_from(target.content.bytes) else {
            return Err(StorageError::Capacity);
        };
        loop {
            let budget = self
                .registry
                .budget(destination, target.content.bytes)
                .await?;
            match store
                .reserve(
                    owner,
                    target,
                    bytes,
                    budget,
                    Some((request, policy.initial)),
                )
                .await?
            {
                Reservation::Accepted => return Ok(Some(TransferStatus::Reserved)),
                Reservation::Existing => {
                    return self.transfer_status(grant, request).await.map(Some);
                }
                Reservation::Resample => continue,
            }
        }
    }

    /// Inspect a saved operation without opening either backend.
    ///
    /// # Errors
    /// Rejects unauthorized, unknown or changed requests. An interrupted
    /// attempt without a confirmed result is `Uncertain`, never `Reserved`.
    pub async fn transfer_status(
        &self,
        grant: &OwnerGrant,
        request: TransferRequest,
    ) -> Result<TransferStatus, StorageError> {
        let owner = self.access.authorize(grant)?;
        progress(&self.transfer(owner, request).await?)
    }

    /// Copy from the live reader and verify the private destination. A staged
    /// or verified retry verifies the same candidate again, never overwrites it.
    ///
    /// # Errors
    /// Refuses unconfirmed attempts, lost ownership, changed policy or
    /// bindings, and any failed read, copy or integrity check.
    pub async fn copy_transfer(
        &self,
        grant: &OwnerGrant,
        request: TransferRequest,
    ) -> Result<(), StorageError> {
        let owner = self.access.authorize(grant)?;
        let transfer = self.transfer(owner, request).await?;
        let status = progress(&transfer)?;
        if status == TransferStatus::Switched {
            return Ok(());
        }
        let source = transfer.source.location();
        let mut write = transfer.copy;
        self.check_transfer(grant, owner, request, source, write.location())
            .await?;
        if status == TransferStatus::Reserved {
            let range = ByteRange {
                offset: 0,
                length: request.reference.content.bytes,
            };
            let mut reader = self.open_range(grant, request.reference, range).await?;
            self.stage_write(owner, &write, &mut *reader).await?;
            drop(reader);
            write = self.transfer(owner, request).await?.copy;
        }
        self.verify_write(owner, &write).await?;
        self.check_transfer(grant, owner, request, source, write.location())
            .await
    }

    /// Commit a verified placement, or acknowledge an exact prior commit.
    /// The owner must still authorize the finalized version. This receipt
    /// does not imply the reference remains live or either copy can be freed.
    ///
    /// # Errors
    /// Refuses unverified, released or changed selections and unavailable or
    /// mismatched backends. Reconcile an ambiguous commit by transfer ID.
    pub async fn switch_transfer(
        &self,
        grant: &OwnerGrant,
        request: TransferRequest,
    ) -> Result<(), StorageError> {
        let owner = self.access.authorize(grant)?;
        let transfer = self.transfer(owner, request).await?;
        match progress(&transfer)? {
            TransferStatus::Switched => return Ok(()),
            TransferStatus::Reserved | TransferStatus::Staged => {
                return Err(StorageError::Conflict);
            }
            TransferStatus::Verified => (),
        }
        if !transfer.source.is_live() {
            return Err(StorageError::Missing);
        }
        let source = self
            .destination(owner, transfer.source.location())
            .await?
            .readable(request.reference, saved_stamp(&transfer.source)?, ())
            .await?;
        let copy = &transfer.copy;
        let candidate = self
            .destination(owner, copy.location())
            .await?
            .verified_copy(copy.reference()?, saved_stamp(copy)?)
            .await?;
        let committed = self
            .registry
            .store
            .switch(owner, request, &transfer)
            .await?;
        drop((source, candidate));
        if committed || self.transfer(owner, request).await?.switched() {
            return Ok(());
        }
        Err(StorageError::Conflict)
    }

    pub(super) async fn transfer(
        &self,
        owner: OwnerId,
        request: TransferRequest,
    ) -> Result<Transfer, StorageError> {
        self.registry
            .store
            .transfer(owner, request)
            .await?
            .ok_or(StorageError::Missing)
    }

    async fn check_transfer(
        &self,
        grant: &OwnerGrant,
        owner: OwnerId,
        request: TransferRequest,
        source: LocationId,
        destination: LocationId,
    ) -> Result<(), StorageError> {
        let policy = self.resolve_policy(grant, request.assignment).await?;
        if policy.initial != source
            || policy.transition.map(|rule| rule.destination) != Some(destination)
            || self.live(owner, request.reference).await?.location() != source
        {
            return Err(StorageError::Conflict);
        }
        Ok(())
    }
}
