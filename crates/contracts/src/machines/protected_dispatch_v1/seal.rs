use crate::binding::Binding;
use crate::machines::dispatch_v1::{AttemptId, AttemptStatus, ProductionStoreId};
use crate::production::dispatch_v1::ConfirmedDispatch;

use super::{Operation, StartDisposition, StartError};

/// Recovery grant for one Production store. The landed status-read grant
/// cannot mutate or terminally seal an instruction.
pub struct ProductionSealGrant(Binding);

pub struct SealAccess {
    binding: Binding,
    production: ProductionStoreId,
}

/// Wire retirement separately from status, preparation and live start.
pub fn bind_seal(production: ProductionStoreId) -> (ProductionSealGrant, SealAccess) {
    let binding = Binding::new();
    (
        ProductionSealGrant(binding.clone()),
        SealAccess {
            binding,
            production,
        },
    )
}

impl SealAccess {
    /// # Errors
    /// Refuses a foreign registration or Production store.
    pub fn authorize(
        &self,
        grant: &ProductionSealGrant,
        store: ProductionStoreId,
    ) -> Result<(), StartError> {
        if self.binding.matches(&grant.0) && self.production == store {
            Ok(())
        } else {
            Err(StartError::Forbidden)
        }
    }
}

/// Journal decision under the same fence as a possible marker commit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SealPlan {
    /// Idempotently establish a tombstone, with no future marker permitted.
    /// Even a snapshot `Expired` is insufficient without a durable seal.
    CommitUnusedSeal,
    PreserveAttempt(AttemptId),
}

impl From<StartDisposition> for SealPlan {
    fn from(disposition: StartDisposition) -> Self {
        match disposition {
            StartDisposition::Status(
                AttemptStatus::Uncertain { attempt } | AttemptStatus::Reconciled { attempt, .. },
            ) => Self::PreserveAttempt(attempt),
            StartDisposition::Status(
                AttemptStatus::Confirmed | AttemptStatus::Claimed | AttemptStatus::Expired,
            )
            | StartDisposition::Candidate => Self::CommitUnusedSeal,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SealResult {
    /// Durable proof this instruction has no marker and cannot acquire one.
    SealedUnused,
    /// Retain protection; use the separate status read for the exact attempt.
    AttemptExists(AttemptId),
}

/// Machines' non-equipment recovery write. No credential, review or command
/// can be minted by retirement; it only closes one unused instruction.
pub trait DispatchRetirement: Send + Sync {
    /// After verifying exact Production abandonment, expiry or cancellation
    /// and intact lineage, serialize with claims and in-flight marker writes.
    /// Establish an immutable unused seal only when no marker exists and none
    /// can still commit. An identical retry returns the original result.
    ///
    /// # Errors
    /// Refuses unauthorized scope, changed binding, unavailable evidence or a
    /// pending/ambiguous commit. Such a refusal never permits release.
    fn seal_unused<'a>(
        &'a self,
        grant: &'a ProductionSealGrant,
        instruction: &'a ConfirmedDispatch,
    ) -> Operation<'a, SealResult>;
}
