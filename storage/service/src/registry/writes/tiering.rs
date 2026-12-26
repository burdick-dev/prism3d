//! Read-only placement decisions. A preview is neither a reservation nor move authority.

use std::collections::HashMap;
use std::ops::Deref;
use std::time::{Duration, SystemTime};

use prism3d_contracts::storage::objects_v1::{
    LocationId, ObjectRef, OwnerGrant, OwnerId, StorageError,
};

use super::LocalObjects;
use crate::registry::capacity::MIN_CHARGE;
use crate::registry::{Capacity, LocalRegistry, destination_error};

/// An owner-assigned policy. The initial location is for new allocations;
/// existing data only moves from that location under an explicit transition.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlacementPolicy {
    pub initial: LocationId,
    pub transition: Option<TierTransition>,
}

/// One transition from the policy's initial location to another enrolled tier.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TierTransition {
    pub destination: LocationId,
    pub trigger: TierTrigger,
}

/// Both thresholds include equality. Space means remaining admission budget,
/// not logical payload size or raw free disk space.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TierTrigger {
    Age(Duration),
    AvailableBytesAtMost(u64),
}

/// The owner supplies the complete unit and its age origin. A project is a
/// single collection, never a set of independently eligible revisions.
#[derive(Clone, Copy)]
pub enum TierUnit<'a> {
    ActiveCapture,
    Finalized {
        reference: ObjectRef,
        finalized_at: SystemTime,
    },
    Collection {
        references: &'a [ObjectRef],
        eligible_since: SystemTime,
    },
}

impl TierUnit<'_> {
    // Avoid scanning a project's history or probing either tier for an
    // active capture or an age rule that cannot yet apply.
    fn eligible(&self, trigger: TierTrigger, now: SystemTime) -> Option<&[ObjectRef]> {
        let (references, since) = match self {
            Self::ActiveCapture => return None,
            Self::Finalized {
                reference,
                finalized_at,
            } => (std::slice::from_ref(reference), *finalized_at),
            Self::Collection {
                references,
                eligible_since,
            } => (*references, *eligible_since),
        };
        match trigger {
            TierTrigger::Age(age) => (now.duration_since(since).ok()? >= age).then_some(references),
            TierTrigger::AvailableBytesAtMost(_) => Some(references),
        }
    }
}

/// One outcome for the entire unit. Estimate a fresh copy of each distinct
/// version; never assume deduplication or reclaimable space on the source.
#[derive(Debug, PartialEq, Eq)]
pub enum TierPreview {
    Stay,
    WouldMove {
        destination: LocationId,
        versions: usize,
        charge_bytes: u64,
    },
    Blocked {
        location: LocationId,
        reason: StorageError,
    },
}

impl<R: Deref<Target = LocalRegistry>> LocalObjects<R> {
    /// Evaluate one owner's selection at a supplied instant without changing
    /// bindings, opening payloads, reserving capacity or authorizing a copy.
    ///
    /// # Errors
    /// Rejects foreign grants and invalid rules. Eligible selections must be
    /// nonempty, live and bound to the source. Reports tier failures in the preview.
    pub async fn preview_tiering(
        &self,
        grant: &OwnerGrant,
        policy: PlacementPolicy,
        unit: TierUnit<'_>,
        now: SystemTime,
    ) -> Result<TierPreview, StorageError> {
        let owner = self.access.authorize(grant)?;
        let Some(rule) = policy.transition else {
            return Ok(TierPreview::Stay);
        };
        if policy.initial == rule.destination {
            return Err(StorageError::Conflict);
        }
        let Some(references) = unit.eligible(rule.trigger, now) else {
            return Ok(TierPreview::Stay);
        };
        let copy = self
            .copy_estimate(owner, policy.initial, references)
            .await?;
        let source = match self.tier_capacity(policy.initial).await {
            Ok(capacity) => capacity,
            Err(reason) => {
                return Ok(TierPreview::Blocked {
                    location: policy.initial,
                    reason,
                });
            }
        };
        if let TierTrigger::AvailableBytesAtMost(limit) = rule.trigger
            && source.available_bytes() > limit
        {
            return Ok(TierPreview::Stay);
        }
        let destination = rule.destination;
        let result = self
            .tier_capacity(destination)
            .await
            .and_then(|capacity| copy.check(&capacity));
        Ok(match result {
            Ok(()) => TierPreview::WouldMove {
                destination,
                versions: copy.versions,
                charge_bytes: copy.charge_bytes,
            },
            Err(reason) => TierPreview::Blocked {
                location: destination,
                reason,
            },
        })
    }

    async fn tier_capacity(&self, location: LocationId) -> Result<Capacity, StorageError> {
        let binding = self
            .registry
            .store
            .binding(location)
            .await
            .map_err(destination_error)?;
        self.registry.capacity_for(&binding).await
    }

    async fn copy_estimate(
        &self,
        owner: OwnerId,
        source: LocationId,
        references: &[ObjectRef],
    ) -> Result<CopyEstimate, StorageError> {
        if references.is_empty() {
            return Err(StorageError::Conflict);
        }
        let mut versions = HashMap::new();
        let mut charge_bytes = 0_u64;
        let mut largest = 0;
        for &reference in references {
            match versions.insert(reference.object, reference.content) {
                Some(previous) if previous == reference.content => continue,
                Some(_) => return Err(StorageError::Conflict),
                None => {}
            }
            if self.live(owner, reference).await?.location() != source {
                return Err(StorageError::Conflict);
            }
            let size = reference.content.bytes;
            largest = largest.max(size);
            charge_bytes = charge_bytes
                .checked_add(size.max(MIN_CHARGE.unsigned_abs()))
                .ok_or(StorageError::Capacity)?;
        }
        Ok(CopyEstimate {
            versions: versions.len(),
            charge_bytes,
            largest,
        })
    }
}

struct CopyEstimate {
    versions: usize,
    charge_bytes: u64,
    largest: u64,
}

impl CopyEstimate {
    fn check(&self, capacity: &Capacity) -> Result<(), StorageError> {
        if capacity.local.is_none() {
            crate::s3::checked_put_length(self.largest)?;
        }
        if self.charge_bytes > capacity.available_bytes() {
            return Err(StorageError::Capacity);
        }
        Ok(())
    }
}
