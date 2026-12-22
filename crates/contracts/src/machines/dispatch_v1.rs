//! Machines' durable dispatch journal read for Production. No start,
//! reauthorization or caller-supplied reconciliation result crosses this port.

use std::future::Future;
use std::pin::Pin;

use super::MachineId;
use crate::binding::Binding;
use crate::host::identity_v1::ProfileId;
use crate::ids::uuid_id;
use crate::projects::protected_input_v1::ExecutionHold;

pub use super::replay_v1::HistoryGeneration;

/// Version of the dispatch journal read, not a command version.
pub const VERSION: u16 = 1;

uuid_id!(
    /// Machines' dispatch journal identity, not a feed ID or a machine ID.
    DispatchStoreId
);
uuid_id!(
    /// The Production store that issued the confirmed instruction.
    ProductionStoreId
);
uuid_id!(
    /// A single Production confirmation, not a request, execution or attempt.
    InstructionId
);
uuid_id!(
    /// One committed Machines pre-wire marker. Not a handle to send.
    AttemptId
);
uuid_id!(
    /// The Machines configuration revision checked for this specific target.
    MachineRevision
);

/// The exact physical machine and configuration, even if subsequently replaced.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MachineBinding {
    pub machine: MachineId,
    pub revision: MachineRevision,
}

/// Authority for interpreting a journal entry or proving its absence.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DispatchHistory {
    pub store: DispatchStoreId,
    pub generation: HistoryGeneration,
}

/// The exact lookup binding journaled with one instruction. The instruction
/// names the immutable confirmed review; this read key is not a command payload.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DispatchBinding {
    pub history: DispatchHistory,
    pub production: ProductionStoreId,
    pub instruction: InstructionId,
    pub execution: ExecutionHold,
    pub target: MachineBinding,
    /// The profile that confirmed, not necessarily the Projects submitter.
    pub confirmer: ProfileId,
}

impl DispatchBinding {
    /// Fence the lookup before interpreting any rows or their absence.
    ///
    /// # Errors
    /// Returns `HistoryChanged` for a foreign journal or divergent generation.
    pub fn check_history(&self, current: DispatchHistory) -> Result<(), StatusError> {
        if self.history == current {
            Ok(())
        } else {
            Err(StatusError::HistoryChanged)
        }
    }

    /// Check a found instruction against its full saved lookup binding.
    ///
    /// # Errors
    /// Returns `HistoryChanged` on a different timeline, or `Conflict` for any
    /// other mismatch, including a changed Projects hold, plate or confirmer.
    pub fn check_lookup(&self, supplied: &Self) -> Result<(), StatusError> {
        supplied.check_history(self.history)?;
        if self == supplied {
            Ok(())
        } else {
            Err(StatusError::Conflict)
        }
    }
}

/// Lookup failures, never evidence that a start did not happen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum StatusError {
    #[error("the caller is not the registered Production reader for this store")]
    Forbidden,
    #[error("Machines cannot verify dispatch status")]
    Unavailable,
    #[error("the supplied instruction binding differs from the journal")]
    Conflict,
    #[error("the lookup refers to another dispatch journal or generation")]
    HistoryChanged,
    #[error("intact journal coverage cannot establish status or absence")]
    ReconciliationRequired,
}

/// Authoritative Machines state; no variant can be exchanged for a live grant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttemptStatus {
    /// Machines has journaled the confirmation but has not claimed it.
    Confirmed,
    /// A single-use claim exists, but no committed attempt marker.
    Claimed,
    /// The unused confirmation is no longer usable; there was no marker.
    Expired,
    /// A marker exists; even a crash before sending requires reconciliation.
    Uncertain { attempt: AttemptId },
    /// Machines has durably resolved the outcome of this specific marker.
    Reconciled {
        attempt: AttemptId,
        outcome: StartOutcome,
    },
}

/// Accepted or independently resolved start result, not print qualification or
/// plate fulfillment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartOutcome {
    Started,
    NotStarted,
}

/// The committed pre-wire marker and its optional durable outcome.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AttemptMarker {
    pub id: AttemptId,
    pub outcome: Option<StartOutcome>,
}

/// Facts Machines decoded from one consistent journal snapshot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JournalFacts {
    pub claimed: bool,
    pub expired: bool,
    pub marker: Option<AttemptMarker>,
}

impl JournalFacts {
    /// Classify the recovery state. An existing marker outranks expiry.
    ///
    /// # Errors
    /// A marker without its single-use claim requires reconciliation.
    pub fn status(self) -> Result<AttemptStatus, StatusError> {
        use AttemptStatus as State;
        match (self.claimed, self.expired, self.marker) {
            (false, _, Some(_)) => Err(StatusError::ReconciliationRequired),
            (true, _, Some(AttemptMarker { id, outcome })) => match outcome {
                Some(outcome) => Ok(State::Reconciled {
                    attempt: id,
                    outcome,
                }),
                None => Ok(State::Uncertain { attempt: id }),
            },
            (_, true, None) => Ok(State::Expired),
            (true, false, None) => Ok(State::Claimed),
            (false, false, None) => Ok(State::Confirmed),
        }
    }
}

/// Proof for the registered Production background recovery reader only.
///
/// ```compile_fail
/// use prism3d_contracts::machines::{dispatch_v1, print_records_v1};
/// fn wrong(access: &dispatch_v1::MachinesDispatchAccess,
///          grant: &print_records_v1::ProjectsPrintGrant,
///          production: dispatch_v1::ProductionStoreId) {
///     let _ = access.authorize(grant, production);
/// }
/// ```
pub struct ProductionDispatchGrant(Binding);

/// Machines' verifier for the release-wired Production store.
pub struct MachinesDispatchAccess {
    binding: Binding,
    production: ProductionStoreId,
}

/// Wire the read port to the registered Production store.
#[must_use]
pub fn bind_production_dispatch(
    production: ProductionStoreId,
) -> (ProductionDispatchGrant, MachinesDispatchAccess) {
    let binding = Binding::new();
    (
        ProductionDispatchGrant(binding.clone()),
        MachinesDispatchAccess {
            binding,
            production,
        },
    )
}

impl MachinesDispatchAccess {
    /// Check the grant and scope before disclosing status or availability.
    ///
    /// # Errors
    /// Returns `Forbidden` for a different registration or Production store.
    pub fn authorize(
        &self,
        grant: &ProductionDispatchGrant,
        production: ProductionStoreId,
    ) -> Result<(), StatusError> {
        if self.binding.matches(&grant.0) && self.production == production {
            Ok(())
        } else {
            Err(StatusError::Forbidden)
        }
    }
}

/// Read-only recovery after a lost reply, even after the human session ends.
pub trait DispatchStatusReader: Send + Sync {
    /// Read the exact instruction status from one consistent owner snapshot.
    /// `Ok(None)` means verified same-history absence with intact coverage.
    /// A known coverage gap or quarantined entry requires reconciliation
    /// instead. A missing or expired instruction is never permission to send.
    ///
    /// # Errors
    /// Refuses unauthorized access, unavailable history, divergent restore,
    /// mismatched bindings and unverifiable journal coverage.
    fn status<'a>(
        &'a self,
        grant: &'a ProductionDispatchGrant,
        binding: &'a DispatchBinding,
    ) -> Pin<Box<dyn Future<Output = Result<Option<AttemptStatus>, StatusError>> + Send + 'a>>;
}
