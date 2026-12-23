use std::time::{Duration, Instant};

use crate::binding::Binding;
use crate::host::identity_v1::Caller;
use crate::machines::dispatch_v1::ProductionStoreId;
use crate::production::dispatch_v1::ConfirmedDispatch;
use crate::projects::protected_input_v1::{InputFormat, Plate};

use super::StartError;

const REVIEW_WINDOW: Duration = Duration::from_secs(120);
const CONFIRMATION_WINDOW: Duration = Duration::from_secs(30);

/// Never persisted or reconstructed during journal recovery.
///
/// ```compile_fail
/// use prism3d_contracts::machines::protected_dispatch_v1::LiveConfirmation;
/// fn replay<'a>(proof: &LiveConfirmation<'a>) -> LiveConfirmation<'a> { (*proof).clone() }
/// ```
///
/// ```compile_fail
/// use prism3d_contracts::machines::protected_dispatch_v1::LiveConfirmation;
/// fn detach(proof: LiveConfirmation<'_>) -> LiveConfirmation<'static> { proof }
/// ```
pub struct LiveConfirmation<'a> {
    binding: Binding,
    instruction: ConfirmedDispatch,
    caller: &'a Caller,
    requested: Instant,
    deadline: Instant,
}

pub struct ConfirmationIssuer {
    binding: Binding,
    production: ProductionStoreId,
}

pub struct MachinesStartAccess(Binding);

/// A matching release binding and payload. The borrowed proof is still live
/// process state, not a marker, a Host authorization or permission to send.
pub struct VerifiedConfirmation<'a>(&'a LiveConfirmation<'a>);

/// Only the installed Production confirmer gets the issuer. A distinct pair
/// has no authority at the Machines adapter wired by the release.
pub fn bind_start(production: ProductionStoreId) -> (ConfirmationIssuer, MachinesStartAccess) {
    let binding = Binding::new();
    (
        ConfirmationIssuer {
            binding: binding.clone(),
            production,
        },
        MachinesStartAccess(binding),
    )
}

impl ConfirmationIssuer {
    /// Wrap a newly, durably confirmed instruction from this store; the issuing
    /// adapter derives the two instants from the original operator actions
    /// and verifies the caller used the same live session through review.
    /// Borrow that exact Host proof for Machines' audience, not a profile ID
    /// or a replacement session for the same profile.
    /// A retry, reread, recovery, or duplicate confirmation never calls this.
    ///
    /// # Errors
    /// Refuses another store, a different confirmer than the original submitter,
    /// input outside the current U1 flow, or invalid/elapsed lifetime.
    pub fn issue<'a>(
        &self,
        caller: &'a Caller,
        instruction: ConfirmedDispatch,
        reviewed: Instant,
        requested: Instant,
        now: Instant,
    ) -> Result<LiveConfirmation<'a>, StartError> {
        let input = instruction.binding.execution.input;
        if instruction.store() != self.production
            || instruction.binding.confirmer != input.submitter
            || instruction.submitter.profile != input.submitter
        {
            return Err(StartError::Forbidden);
        }
        if input.selection.plate != Plate::Loose || input.original.format != InputFormat::Gcode {
            return Err(StartError::NotReady);
        }
        let review_deadline = reviewed
            .checked_add(REVIEW_WINDOW)
            .filter(|_| reviewed <= requested)
            .ok_or(StartError::Expired)?;
        let confirmation_deadline = requested
            .checked_add(CONFIRMATION_WINDOW)
            .ok_or(StartError::Expired)?;
        let proof = LiveConfirmation {
            binding: self.binding.clone(),
            instruction,
            caller,
            requested,
            deadline: review_deadline.min(confirmation_deadline),
        };
        proof.check_live(now)?;
        Ok(proof)
    }
}

impl MachinesStartAccess {
    /// Check release provenance and exact payload before consulting a journal.
    /// This is not a check of current Host, Projects, Production or Machines state.
    ///
    /// # Errors
    /// Refuses a foreign proof or any change to its confirmed payload.
    pub fn verify<'a>(
        &self,
        proof: &'a LiveConfirmation<'a>,
        instruction: &ConfirmedDispatch,
    ) -> Result<VerifiedConfirmation<'a>, StartError> {
        if !self.0.matches(&proof.binding) {
            return Err(StartError::Forbidden);
        }
        if proof.instruction != *instruction {
            return Err(StartError::Conflict);
        }
        Ok(VerifiedConfirmation(proof))
    }
}

impl VerifiedConfirmation<'_> {
    /// Use the payload proven by the bound Production issuer, never an
    /// independent set of read/check parameters provided by another caller.
    #[must_use]
    pub fn instruction(&self) -> &ConfirmedDispatch {
        &self.0.instruction
    }

    pub(super) fn caller(&self) -> &Caller {
        self.0.caller
    }

    pub(super) fn deadline(&self) -> Instant {
        self.0.deadline
    }

    /// Check after blocking waits, including at the final send boundary. Neither
    /// a slow preflight nor a wall-clock change extends this process-local window.
    ///
    /// # Errors
    /// Refuses a time before the original request or at/after the deadline.
    pub fn check_live(&self, now: Instant) -> Result<(), StartError> {
        self.0.check_live(now)
    }
}

impl LiveConfirmation<'_> {
    fn check_live(&self, now: Instant) -> Result<(), StartError> {
        if now < self.requested || now >= self.deadline {
            Err(StartError::Expired)
        } else {
            Ok(())
        }
    }
}
