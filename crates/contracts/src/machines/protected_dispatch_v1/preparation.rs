use crate::binding::Binding;
use crate::host::identity_v1::{Caller, ProfileId};
use crate::machines::MachineId;
use crate::machines::dispatch_v1::{MachineBinding, ProductionStoreId};
use crate::machines::readiness_v1::BedRevision;
use crate::production::dispatch_v1::{
    BedReviewId, ReservationVersion, TransferId, U1Mapping, U1Surface,
};
use crate::projects::protected_input_v1::ExecutionHold;

use super::{Operation, StartError};

/// Exact reserved input, not browser-supplied bytes or a machine destination.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TransferTarget {
    pub production: ProductionStoreId,
    pub reservation: ReservationVersion,
    pub execution: ExecutionHold,
    pub target: MachineBinding,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VerifiedTransfer {
    pub binding: TransferTarget,
    pub id: TransferId,
}

/// The Machines record of what the operator must review. An ID is not an
/// answer, and none of these fields confers clearance.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BedReview {
    pub id: BedReviewId,
    pub revision: BedRevision,
    pub transfer: VerifiedTransfer,
    pub operator: ProfileId,
    pub mapping: U1Mapping,
    pub advisory: Option<PlateAdvisory>,
}

/// A presentation diagnostic, never positive or negative clearance evidence.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlateAdvisory {
    Match,
    Change,
    Alignment,
    Lighting,
    Proportions,
    Unavailable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BedAnswer {
    NotClear,
    /// The operator observed this exact physical machine and installed surface.
    Clear {
        machine: MachineId,
        installed: U1Surface,
    },
}

impl BedReview {
    /// Validate the reported observation after spending the answer. The owner
    /// still checks the binding and current live evidence; the advisory is ignored.
    ///
    /// # Errors
    /// Refuses a negative answer, another machine or a mismatched surface.
    pub fn check_answer(&self, answer: BedAnswer) -> Result<(), StartError> {
        if answer
            != (BedAnswer::Clear {
                machine: self.transfer.binding.target.machine,
                installed: self.mapping.surface,
            })
        {
            return Err(StartError::NotReady);
        }
        Ok(())
    }
}

pub struct ProductionPreparationGrant(Binding);

pub struct PreparationAccess {
    binding: Binding,
    production: ProductionStoreId,
}

/// Wire only the installed Production preparation workflow, independently of
/// recovery, conditional placement, readiness and instruction confirmation.
pub fn bind_preparation(
    production: ProductionStoreId,
) -> (ProductionPreparationGrant, PreparationAccess) {
    let binding = Binding::new();
    (
        ProductionPreparationGrant(binding.clone()),
        PreparationAccess {
            binding,
            production,
        },
    )
}

impl PreparationAccess {
    /// Check scope before disclosing input, transfer or machine state.
    ///
    /// # Errors
    /// Refuses an unregistered caller or a foreign Production store.
    pub fn verify(
        &self,
        grant: &ProductionPreparationGrant,
        target: TransferTarget,
    ) -> Result<(), StartError> {
        if self.binding.matches(&grant.0) && self.production == target.production {
            Ok(())
        } else {
            Err(StartError::Forbidden)
        }
    }
}

/// Machines' pre-start checks for the current U1 path. Advancing one phase
/// never advances the next or yields execution authority.
pub trait StartPreparation: Send + Sync {
    /// Stage verified, protected original bytes to a private destination with
    /// start disabled, or reverify an already acknowledged exact transfer.
    /// A missing receipt requires reconciliation: no re-upload after ambiguity.
    fn stage<'a>(
        &'a self,
        grant: &'a ProductionPreparationGrant,
        caller: &'a Caller,
        target: TransferTarget,
    ) -> Operation<'a, VerifiedTransfer>;

    /// Open a fresh review for the original submitter, superseding prior
    /// unused evidence. Verify the protected input, transfer and live setup.
    fn review_bed<'a>(
        &'a self,
        grant: &'a ProductionPreparationGrant,
        caller: &'a Caller,
        transfer: VerifiedTransfer,
    ) -> Operation<'a, BedReview>;

    /// Spend the one answer even on refusal. Verify that the operator's
    /// observation matches the same printer and surface; do not set a
    /// device-wide clearance or infer it from a diagnostic or idle status.
    fn answer_bed<'a>(
        &'a self,
        grant: &'a ProductionPreparationGrant,
        caller: &'a Caller,
        review: &'a BedReview,
        answer: BedAnswer,
    ) -> Operation<'a, ()>;
}
