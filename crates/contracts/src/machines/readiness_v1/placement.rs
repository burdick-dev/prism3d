use std::future::Future;
use std::pin::Pin;
use std::time::{Duration, Instant};

use super::Window;
use crate::binding::Binding;
use crate::host::identity_v1::Caller;
use crate::ids::uuid_id;
use crate::machines::dispatch_v1::MachineRevision;
use crate::machines::materials_v1::Availability;
use crate::machines::{MachineId, Position, ReportedTag};

// A stalled picker must reread rather than keep a review usable indefinitely.
const REVIEW_MAX_AGE: Duration = Duration::from_secs(120);

uuid_id!(
    /// Equality token for the exact placement facts, not a feed cursor.
    PlacementRevision
);

/// Exact mounted position; a serial-bearing AMS moved to another port or
/// machine must be reviewed again even if Filament follows its place identity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlacementTarget {
    pub machine: MachineId,
    pub position: Position,
}

/// A current, addressable destination only. A detached or former holder is
/// not a destination, even when it still has inventory in Filament.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlacementState {
    /// The current default external holder where no attached holder is reported.
    ManualExternal,
    /// A known slot in an attached AMS, even if its occupancy is unreported.
    AttachedAms(PlacementReport),
    /// A current external holder represented by an attached position.
    AttachedExternal(PlacementReport),
}

impl PlacementState {
    fn report(&self) -> &PlacementReport {
        match self {
            Self::ManualExternal => &PlacementReport::Unreported,
            Self::AttachedAms(report) | Self::AttachedExternal(report) => report,
        }
    }
}

/// Latest committed report used for placement, never live physical clearance.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlacementReport {
    Unreported,
    Empty,
    Loaded { tag: Option<ReportedTag> },
}

/// Machine-side facts of the reviewed destination. Machines advances `revision`
/// for changes that affect placement, including changed material/color or
/// resumed reporting, not a remaining-percentage-only update.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlacementSnapshot {
    pub target: PlacementTarget,
    pub configuration: MachineRevision,
    pub revision: PlacementRevision,
    pub availability: Availability,
    pub state: PlacementState,
}

/// The additional Machines condition for the Filament operation being saved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlacementRequirement<'a> {
    Unchanged,
    /// A transfer from a former holder cannot overwrite a new sensor reading.
    UnreportedExternal,
    ReportedTag(&'a ReportedTag),
}

/// The exact destination of this save, not just the target named by the review.
pub struct PlacementCheck<'a> {
    pub destination: &'a PlacementTarget,
    pub reviewed: &'a PlacementReview,
    pub requirement: PlacementRequirement<'a>,
}

/// A refusal does not permit a placement, displacement or tag link.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum PlacementError {
    #[error("the caller cannot use the placement read")]
    Forbidden,
    #[error("Machines cannot verify or fence the placement facts")]
    Unavailable,
    #[error("no such current placement destination")]
    TargetMissing,
    #[error("the reviewed placement is no longer current")]
    Changed,
    #[error("the placement review has expired or is not yet valid")]
    Expired,
    #[error("the transfer target is not a current unreported external holder")]
    NotUnreportedExternal,
    #[error("the exact tag is not currently reported in that slot")]
    TagNotReported,
}

impl PlacementRequirement<'_> {
    fn check(self, snapshot: &PlacementSnapshot) -> Result<(), PlacementError> {
        match self {
            Self::Unchanged => Ok(()),
            Self::UnreportedExternal => match &snapshot.state {
                PlacementState::ManualExternal
                | PlacementState::AttachedExternal(PlacementReport::Unreported) => Ok(()),
                PlacementState::AttachedAms(_) | PlacementState::AttachedExternal(_) => {
                    Err(PlacementError::NotUnreportedExternal)
                }
            },
            Self::ReportedTag(expected) => {
                if snapshot.availability == Availability::Online
                    && matches!(snapshot.state.report(), PlacementReport::Loaded { tag: Some(tag) } if tag == expected)
                {
                    Ok(())
                } else {
                    Err(PlacementError::TagNotReported)
                }
            }
        }
    }
}

/// A process-local review from the matching Machines adapter. Not a hold,
/// authorization, or evidence that the destination is physically empty.
pub struct PlacementReview {
    binding: Binding,
    snapshot: PlacementSnapshot,
    window: Window,
}

impl PlacementReview {
    /// Machine facts to present alongside Filament's local placement state.
    #[must_use]
    pub fn snapshot(&self) -> &PlacementSnapshot {
        &self.snapshot
    }

    /// Exclusive deadline, anchored to the original owner read.
    #[must_use]
    pub fn expires_at(&self) -> Instant {
        self.window.until
    }
}

/// Read fence for a bounded Filament-local transaction. Drop only after the
/// transaction has definitively committed or rolled back. Expiry never
/// releases a guard while a local commit could still succeed.
#[must_use = "hold the placement facts through the Filament commit or rollback"]
pub struct PlacementHold {
    _guard: Box<dyn Send>,
    window: Window,
}

impl PlacementHold {
    /// Check the original deadline immediately before initiating the local commit.
    ///
    /// # Errors
    /// Returns `Expired` outside the original review window.
    pub fn check_deadline(&self, now: Instant) -> Result<(), PlacementError> {
        if self.window.includes(now) {
            Ok(())
        } else {
            Err(PlacementError::Expired)
        }
    }
}

/// Process-local proof for the registered Filament placement consumer only.
///
/// ```compile_fail
/// use prism3d_contracts::machines::{materials_v1, readiness_v1};
/// fn wrong(access: &readiness_v1::MachinesPlacementAccess,
///          grant: &materials_v1::FilamentMaterialsGrant) {
///     let _ = access.authorize(grant);
/// }
/// ```
pub struct FilamentPlacementGrant(Binding);

/// Machines' verifier for that placement consumer, not for materials replay.
pub struct MachinesPlacementAccess(Binding);

/// Wire a new pair for the placement read and fence.
#[must_use]
pub fn bind_filament_placement() -> (FilamentPlacementGrant, MachinesPlacementAccess) {
    let binding = Binding::new();
    (
        FilamentPlacementGrant(binding.clone()),
        MachinesPlacementAccess(binding),
    )
}

impl MachinesPlacementAccess {
    /// Verify registration before consulting or disclosing owner state.
    ///
    /// # Errors
    /// Returns `Forbidden` for another registration. Separately verify the
    /// current Host caller for the inventory operation.
    pub fn authorize(&self, grant: &FilamentPlacementGrant) -> Result<(), PlacementError> {
        if self.0.matches(&grant.0) {
            Ok(())
        } else {
            Err(PlacementError::Forbidden)
        }
    }

    /// Publish a review at the linearization time of the exact owner read.
    ///
    /// # Errors
    /// Returns `Unavailable` if a bounded window cannot be represented.
    pub fn review(
        &self,
        snapshot: PlacementSnapshot,
        checked_at: Instant,
    ) -> Result<PlacementReview, PlacementError> {
        let window =
            Window::capped(checked_at, REVIEW_MAX_AGE).ok_or(PlacementError::Unavailable)?;
        Ok(PlacementReview {
            binding: self.0.clone(),
            snapshot,
            window,
        })
    }

    /// Compare after acquiring the Machines fence and rereading current facts.
    /// The owned guard must exclude updates to those facts, including insertion
    /// of a first report and topology changes that end a manual fallback.
    ///
    /// # Errors
    /// Rejects a foreign review, expiry, changed/missing facts or a requirement
    /// that cannot be met by the exact reviewed evidence. On failure the guard drops.
    pub fn fence(
        &self,
        check: PlacementCheck<'_>,
        current: Option<&PlacementSnapshot>,
        now: Instant,
        guard: impl Send + 'static,
    ) -> Result<PlacementHold, PlacementError> {
        let reviewed = check.reviewed;
        if !self.0.matches(&reviewed.binding) {
            return Err(PlacementError::Changed);
        }
        if !reviewed.window.includes(now) {
            return Err(PlacementError::Expired);
        }
        if check.destination != &reviewed.snapshot.target || current != Some(&reviewed.snapshot) {
            return Err(PlacementError::Changed);
        }
        check.requirement.check(&reviewed.snapshot)?;
        Ok(PlacementHold {
            _guard: Box::new(guard),
            window: reviewed.window,
        })
    }
}

/// Asynchronous operation of the release-wired placement port.
pub type PlacementOperation<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, PlacementError>> + Send + 'a>>;

/// Read-only on Machines. Filament owns occupant, source place, spool/tag
/// policy and the local commit, including the authority to change inventory.
pub trait PlacementReader: Send + Sync {
    /// Resolve exactly one current destination, never search by name or fall
    /// back to a different machine, holder, AMS serial or slot.
    ///
    /// # Errors
    /// Refuses a wrong binding or current caller, an unverifiable owner, or a
    /// known missing/retired destination.
    fn current_placement<'a>(
        &'a self,
        grant: &'a FilamentPlacementGrant,
        caller: &'a Caller,
        target: &'a PlacementTarget,
    ) -> PlacementOperation<'a, PlacementReview>;

    /// After authorizing the current caller, hold the exact unchanged evidence
    /// through a short Filament-local validation and commit. Do not perform
    /// device I/O, wait for human input or acquire another owner under the hold.
    ///
    /// # Errors
    /// Refuses unauthorized calls, unavailable fences, expired reviews and
    /// changed or unverifiable placement evidence.
    fn hold_placement<'a>(
        &'a self,
        grant: &'a FilamentPlacementGrant,
        caller: &'a Caller,
        check: PlacementCheck<'a>,
    ) -> PlacementOperation<'a, PlacementHold>;
}
