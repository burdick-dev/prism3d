use std::time::Instant;

use crate::host::identity_v1::Caller;
use crate::production::dispatch_v1::ConfirmedDispatch;

use super::{Operation, StartError, VerifiedConfirmation};

/// Release-owned coordination between local authority writers. Only Machines'
/// final-start adapter gets this port. A required writer outside the fence,
/// or a failure to bound/establish the fence, is `Unavailable`.
pub trait StartCoordinator: Send + Sync {
    /// Lock the writer fence for this exact live instruction. Competing edits
    /// serialize at the same boundary; do not use a process-local coordinator
    /// if any relevant writer runs in an independent process.
    fn hold<'a>(
        &'a self,
        confirmation: &'a VerifiedConfirmation<'_>,
    ) -> Operation<'a, Box<dyn FinalStartFence + 'a>>;
}

/// The release's final writer fence, already held by the adapter. This is not a
/// series of cached reads. Participating writers must serialize invalidations
/// with the checks, Machines' claim/marker commit, and one bounded wire handoff.
/// An adapter unable to establish that ordering must not call the checks or send.
pub trait FinalStartFence: Send {
    /// Recheck the original credential and the exact recorded grant revision,
    /// not just the same profile or newly eligible permissions. Return the
    /// Host credential's monotonic expiry bound.
    fn grant<'a>(
        &'a mut self,
        caller: &'a Caller,
        instruction: &'a ConfirmedDispatch,
    ) -> Operation<'a, Instant>;

    /// Production checks generation, exact live reservation and confirmation,
    /// cancellation, and the exact Projects hold is still protected.
    fn reservation<'a>(&'a mut self, instruction: &'a ConfirmedDispatch) -> Operation<'a, ()>;

    /// Machines rechecks physical binding, exclusive execution, readiness,
    /// preflight, unchanged verified transfer and matching direct tool. Refuse
    /// if no equivalent exclusion or device condition covers external writers
    /// and state changes through irreversible handoff. Return the expiry bound
    /// of all live evidence used by the machine and bed checks.
    fn machine<'a>(&'a mut self, instruction: &'a ConfirmedDispatch) -> Operation<'a, Instant>;

    /// Same on-site review, actor, surface, machine, transfer and bed revision.
    fn review<'a>(&'a mut self, instruction: &'a ConfirmedDispatch) -> Operation<'a, ()>;

    fn now(&self) -> Instant;
}

/// Earliest expiry of the verified gates. Still time-only evidence: there is
/// no send authority without the continuing writer fence and committed marker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StartDeadline(Instant);

impl StartDeadline {
    /// Check under the same fence at final marker eligibility and immediately
    /// at irreversible handoff. An already committed marker is kept on expiry.
    ///
    /// # Errors
    /// Refuses a time at or after the earliest deadline.
    pub fn check_live(self, now: Instant) -> Result<(), StartError> {
        if now >= self.0 {
            Err(StartError::Expired)
        } else {
            Ok(())
        }
    }
}

/// Applies ADR 0009 gate precedence using the payload bound by the proof. The
/// owner first verifies the proof's release binding and intact journal history.
/// Success authorizes no wire send by itself: keep holding the same fence,
/// commit the single-use Machines claim/attempt, and check the deadline again.
///
/// # Errors
/// Reports the first failed check, or expiry while waiting for any of them.
pub async fn recheck(
    fence: &mut dyn FinalStartFence,
    proof: &VerifiedConfirmation<'_>,
) -> Result<StartDeadline, StartError> {
    let instruction = proof.instruction();
    let credential = fence.grant(proof.caller(), instruction).await?;
    fence.reservation(instruction).await?;
    let live_evidence = fence.machine(instruction).await?;
    fence.review(instruction).await?;
    let now = fence.now();
    proof.check_live(now)?;
    let deadline = StartDeadline(proof.deadline().min(credential).min(live_evidence));
    deadline.check_live(now)?;
    Ok(deadline)
}
