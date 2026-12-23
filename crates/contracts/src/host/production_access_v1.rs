//! Narrow Host reads for Production's recorded submitter checks, not dispatch authority.

use std::future::Future;
use std::pin::Pin;

use crate::binding::Binding;
use crate::host::identity_v1::{Caller, IdentityError, ProfileId};
use crate::ids::uuid_id;
use crate::machines::MachineId;

/// Version of the in-process interface.
pub const VERSION: u16 = 1;

uuid_id!(
    /// Opaque Host grant equality token, never a role or credential. A grant
    /// change must not reuse a prior token, including after divergent restore.
    GrantRevision
);

/// Host grant observed at submission. Production persists this exact pair in
/// its own record. It is lookup input, not proof of identity or present rights.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecordedSubmitter {
    pub profile: ProfileId,
    pub revision: GrantRevision,
}

/// Process-local permission to check only the recorded Production submitter.
pub struct ProductionAccessGrant(Binding);

/// Host's verifier for the registered Production instance.
pub struct ProductionAccess(Binding);

/// Wire one pair for the included Production owner, not a generic profile API.
#[must_use]
pub fn bind_production_access() -> (ProductionAccessGrant, ProductionAccess) {
    let binding = Binding::new();
    (
        ProductionAccessGrant(binding.clone()),
        ProductionAccess(binding),
    )
}

impl ProductionAccess {
    /// Verify the release grant before opening caller evidence or reading Host state.
    ///
    /// # Errors
    /// Returns `Forbidden` for a different registration.
    pub fn authorize(&self, grant: &ProductionAccessGrant) -> Result<(), ProductionAccessError> {
        if self.0.matches(&grant.0) {
            Ok(())
        } else {
            Err(ProductionAccessError::Forbidden)
        }
    }
}

/// Whether Production should show its existing submitter access hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubmitterStatus {
    /// The exact recorded grant is still current. This is not permission to assign.
    Current,
    /// The profile is missing, suspended, or its grant no longer matches.
    Held,
}

/// A current read of the recorded submitter's authority for one machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubmitterAssignment {
    Eligible,
    Refused,
}

/// Failure to check recorded submitter state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ProductionAccessError {
    #[error("the caller has no access to Production submitter checks")]
    Forbidden,
    #[error(transparent)]
    Identity(#[from] IdentityError),
    #[error("the host cannot verify the submitter's current grant")]
    Unavailable,
}

/// Object-safe asynchronous operation of the Production submitter port.
pub type Operation<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, ProductionAccessError>> + Send + 'a>>;

/// Host decisions for the release-wired Production owner. None of these reads
/// hold a grant across a write, supply the acting person's authority or authorize a start.
pub trait ProductionSubmitters: Send + Sync {
    /// Verify the Production audience, current signed-in caller and `Submit`
    /// action, and capture the profile and revision from the same decision.
    ///
    /// # Errors
    /// Refuses invalid registrations or admission, denied submission and
    /// unavailable Host verification; never captures a Guest.
    fn capture_submitter<'a>(
        &'a self,
        grant: &'a ProductionAccessGrant,
        caller: &'a Caller,
    ) -> Operation<'a, RecordedSubmitter>;

    /// Evaluate the queue's access hold from the exact pair in a Production
    /// submission. Production checks its viewer separately.
    ///
    /// # Errors
    /// Rejects foreign registrations and unverifiable state. Unavailability is
    /// not evidence that the recorded grant is current or that the profile is gone.
    fn submitter_status<'a>(
        &'a self,
        grant: &'a ProductionAccessGrant,
        submitter: RecordedSubmitter,
    ) -> Operation<'a, SubmitterStatus>;

    /// In one current Host read, require the exact recorded grant and evaluate
    /// its `Assign` scope for the authoritative machine selected by Production.
    /// Never look up a newer grant as a substitute. The actor's current `ManageRequest`
    /// and `Assign` decisions, owner predicates, and write-time ordering are separate.
    ///
    /// # Errors
    /// Rejects foreign registrations or unverifiable state. Definite denial
    /// returns `Refused` and does not distinguish other profiles' grant details.
    fn submitter_assignment<'a>(
        &'a self,
        grant: &'a ProductionAccessGrant,
        submitter: RecordedSubmitter,
        machine: MachineId,
    ) -> Operation<'a, SubmitterAssignment>;
}
