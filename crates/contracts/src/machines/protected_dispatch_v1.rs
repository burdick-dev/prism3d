//! The Machines end of a single, explicitly confirmed Production start.
//! This module contains port and ordering code, not a device or store adapter.

mod confirmation;
mod fence;
mod preparation;
mod seal;

use std::future::Future;
use std::pin::Pin;

use crate::production::dispatch_v1::ConfirmedDispatch;

use super::dispatch_v1::{AttemptStatus, DispatchHistory};

pub use confirmation::{
    ConfirmationIssuer, LiveConfirmation, MachinesStartAccess, VerifiedConfirmation, bind_start,
};
pub use fence::{FinalStartFence, StartCoordinator, StartDeadline, recheck};
pub use preparation::{
    BedAnswer, BedReview, PlateAdvisory, PreparationAccess, ProductionPreparationGrant,
    StartPreparation, TransferTarget, VerifiedTransfer, bind_preparation,
};
pub use seal::{
    DispatchRetirement, ProductionSealGrant, SealAccess, SealPlan, SealResult, bind_seal,
};

pub const VERSION: u16 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum StartError {
    #[error("unregistered caller, non-matching confirmer or revoked authority")]
    Forbidden,
    #[error("required owner, evidence or writer ordering cannot be established")]
    Unavailable,
    #[error("the instruction, reservation or machine binding changed")]
    Conflict,
    #[error("input, verified transfer, capability or clearance is not ready")]
    NotReady,
    #[error("the live review or confirmation has expired")]
    Expired,
    #[error("divergent or incomplete history requires reconciliation")]
    ReconciliationRequired,
}

/// Exact entry, read from the current Machines journal under the writer fence.
pub struct ExistingStart<'a> {
    pub instruction: &'a ConfirmedDispatch,
    pub status: AttemptStatus,
}

/// Compare the instruction and execution in the same owner snapshot. An exact
/// entry outranks other observations of the execution; absence is usable only
/// with intact coverage and no earlier possible start or live claim.
pub enum JournalLookup<'a> {
    Existing(ExistingStart<'a>),
    VerifiedUnused,
    ExecutionOccupied,
    Unverifiable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartDisposition {
    /// Same instruction and payload. Return status without any new attempt.
    Status(AttemptStatus),
    /// This is not permission to claim: all final checks still apply.
    Candidate,
}

impl JournalLookup<'_> {
    /// Decide whether to return status, refuse, or enter final validation.
    ///
    /// # Errors
    /// Refuses a changed payload, occupied execution or unverifiable history.
    pub fn classify(
        self,
        history: DispatchHistory,
        submitted: &ConfirmedDispatch,
    ) -> Result<StartDisposition, StartError> {
        if submitted.binding.history != history {
            return Err(StartError::ReconciliationRequired);
        }
        match self {
            Self::Existing(entry) if entry.instruction == submitted => {
                Ok(StartDisposition::Status(entry.status))
            }
            Self::Existing(_) | Self::ExecutionOccupied => Err(StartError::Conflict),
            Self::VerifiedUnused => Ok(StartDisposition::Candidate),
            Self::Unverifiable => Err(StartError::ReconciliationRequired),
        }
    }
}

/// Object-safe asynchronous port operation.
pub type Operation<'a, T> = Pin<Box<dyn Future<Output = Result<T, StartError>> + Send + 'a>>;

/// Direct invocation by the release's Production workflow. No network API,
/// background retry, or command accepted from a replay or status read.
pub trait ProtectedDispatch: Send + Sync {
    /// Consume live confirmation for this exact payload and current caller.
    /// Verify the release binding and caller before disclosing status. Compare
    /// the exact payload and journal generation before interpreting a duplicate;
    /// reply with status for an identical committed instruction
    /// without claiming again. Refuse any different payload under the same ID.
    /// Preserve the single-use invariant per execution and exclusivity per
    /// physical machine, including after an expiry or unresolved possible start.
    ///
    /// An unanswered call is resolved through `DispatchStatusReader`, never
    /// through another invocation. After a durable marker, surface its status
    /// regardless of any later refusal to send or loss of acknowledgement.
    fn start<'a>(
        &'a self,
        confirmation: LiveConfirmation<'a>,
        instruction: &'a ConfirmedDispatch,
    ) -> Operation<'a, AttemptStatus>;
}
