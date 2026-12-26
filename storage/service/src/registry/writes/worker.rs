//! One supervised loop per owner. The owner journal, not an in-memory queue
//! or a scan of Storage publications, determines what can be attempted.

use std::ops::Deref;
use std::time::{Duration, SystemTime};

use prism3d_contracts::storage::objects_v1::{Operation, OwnerGrant, StorageError};
use tokio::sync::oneshot;
use tokio::time::timeout;

use super::{LocalObjects, TransferRequest, TransferStatus};
use crate::registry::LocalRegistry;

/// The operation that could not be confirmed. Never infer retry safety
/// from this alone; the journal decides whether an upload can be repeated.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TierStep {
    Reconcile,
    Authorize,
    Reserve,
    Copy,
    Switch,
}

/// Safe to record alongside the owner's operation ID. No backend details,
/// private paths, or credentials are included.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TierOutcome {
    Stay,
    Switched,
    Blocked {
        step: TierStep,
        reason: StorageError,
    },
}

/// Trusted owner-side journal and domain checks for independent versions.
/// Collections must instead use their owner's verified whole-collection move.
pub trait TieringOwner: Send + Sync {
    /// Keeps this exact selection eligible through the protected operation.
    /// Do not hold a database transaction over Storage I/O.
    type Permit: Send;

    /// Select at most one durable intent, including unacknowledged retries.
    /// Rotate past blocked work; `None` means idle, not end of service.
    fn next(&self, now: SystemTime) -> Operation<'_, Option<TransferRequest>>;

    /// Confirm the current membership, authorization and finalization time.
    /// Return `None` for ineligible work such as a capture still in progress.
    /// Storage asks separately before preparation and before the switch.
    fn authorize(&self, request: TransferRequest) -> Operation<'_, Option<Self::Permit>>;

    /// Persist the outcome against the exact request before selecting again.
    /// A lost acknowledgement must leave the same intent available for replay.
    fn record(&self, request: TransferRequest, outcome: TierOutcome) -> Operation<'_, ()>;
}

impl<R: Deref<Target = LocalRegistry>> LocalObjects<R> {
    /// Run on an owner-supervised task. Wait one interval before each
    /// selection, including after slow work; do not overlap or catch up.
    /// Sending or dropping `stop` lets the current attempt finish reporting.
    ///
    /// # Errors
    /// Refuses a foreign grant or zero interval. Selection or reporting
    /// failures stop the loop for supervision; individual blocks do not.
    pub async fn run_tiering(
        &self,
        grant: &OwnerGrant,
        owner: &impl TieringOwner,
        interval: Duration,
        now: impl Fn() -> SystemTime,
        mut stop: oneshot::Receiver<()>,
    ) -> Result<(), StorageError> {
        self.access.authorize(grant)?;
        if interval.is_zero() {
            return Err(StorageError::Conflict);
        }
        while timeout(interval, &mut stop).await.is_err() {
            let at = now();
            if let Some(request) = owner.next(at).await? {
                let outcome = self.tier_one(grant, owner, request, at).await;
                owner.record(request, outcome).await?;
            }
        }
        Ok(())
    }

    async fn tier_one(
        &self,
        grant: &OwnerGrant,
        owner: &impl TieringOwner,
        request: TransferRequest,
        now: SystemTime,
    ) -> TierOutcome {
        // A committed switch can outlive the rule or the owner's live link.
        // Acknowledge it without asking for permission to start a new move.
        let saved = match self.transfer_status(grant, request).await {
            Ok(TransferStatus::Switched) => return TierOutcome::Switched,
            Ok(TransferStatus::Verified) => return self.finish_tier(grant, owner, request).await,
            Ok(status @ (TransferStatus::Reserved | TransferStatus::Staged)) => Some(status),
            Err(StorageError::Missing) => None,
            Err(reason) => return blocked(TierStep::Reconcile, reason),
        };
        let permit = match owner.authorize(request).await {
            Ok(Some(permit)) => permit,
            Ok(None) if saved.is_none() => return TierOutcome::Stay,
            Ok(None) => return blocked(TierStep::Authorize, StorageError::Conflict),
            Err(reason) => return blocked(TierStep::Authorize, reason),
        };
        let status = if let Some(status) = saved {
            status
        } else {
            match self.reserve_transfer(grant, request, now).await {
                Ok(None) => return TierOutcome::Stay,
                Ok(Some(status)) => status,
                Err(reason) => return blocked(TierStep::Reserve, reason),
            }
        };
        match status {
            TransferStatus::Switched => return TierOutcome::Switched,
            TransferStatus::Reserved | TransferStatus::Staged => {
                if let Err(reason) = self.copy_transfer(grant, request).await {
                    return blocked(TierStep::Copy, reason);
                }
            }
            // The switch itself reopens and verifies the candidate.
            TransferStatus::Verified => (),
        }
        drop(permit);
        self.finish_tier(grant, owner, request).await
    }

    // The owner's selection can change during a long copy or across restart.
    // Keep the new permit through verification and the conditional update.
    async fn finish_tier(
        &self,
        grant: &OwnerGrant,
        owner: &impl TieringOwner,
        request: TransferRequest,
    ) -> TierOutcome {
        let _permit = match owner.authorize(request).await {
            Ok(Some(permit)) => permit,
            Ok(None) => return blocked(TierStep::Authorize, StorageError::Conflict),
            Err(reason) => return blocked(TierStep::Authorize, reason),
        };
        match self.switch_transfer(grant, request).await {
            Ok(()) => TierOutcome::Switched,
            Err(reason) => blocked(TierStep::Switch, reason),
        }
    }
}

fn blocked(step: TierStep, reason: StorageError) -> TierOutcome {
    TierOutcome::Blocked { step, reason }
}
