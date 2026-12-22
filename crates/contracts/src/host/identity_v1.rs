//! Host decisions for a caller verified at ingress, not a session or proxy API.

use std::any::Any;
use std::future::Future;
use std::pin::Pin;

use crate::binding::Binding;
use crate::ids::uuid_id;
use crate::machines::MachineId;

/// Version of the in-process interface.
pub const VERSION: u16 = 1;

uuid_id!(
    /// An installation's durable local profile. Not admission or a grant.
    ProfileId
);

/// An opaque request context; not serializable, clonable or a durable grant.
///
/// ```compile_fail
/// use prism3d_contracts::host::identity_v1::{Caller, ProfileId};
/// fn impersonate(profile: ProfileId) -> Caller { profile.into() }
/// ```
pub struct Caller {
    audience: Binding,
    evidence: Box<dyn Any + Send + Sync>,
}

/// Minting half of a binding, held by trusted Host ingress, never by an app.
pub struct CallerIssuer(Binding);

/// Evidence-opening half, held by the Host identity adapter for that audience.
pub struct CallerAudience(Binding);

/// The release gives a distinct binding to each registered caller audience.
/// A binding made elsewhere cannot mint callers for a registered audience.
#[must_use]
pub fn bind_caller_audience() -> (CallerIssuer, CallerAudience) {
    let binding = Binding::new();
    (CallerIssuer(binding.clone()), CallerAudience(binding))
}

impl CallerIssuer {
    /// Wrap Host-private evidence for this request after ingress verification.
    /// The adapter needs enough provenance to recheck the original sign-in and
    /// expiry, not just its profile, role, or a previously computed decision.
    #[must_use]
    pub fn issue<T: Any + Send + Sync>(&self, evidence: T) -> Caller {
        Caller {
            audience: self.0.clone(),
            evidence: Box::new(evidence),
        }
    }
}

impl CallerAudience {
    /// Open only evidence created for this audience.
    ///
    /// # Errors
    /// Returns `NotAdmitted` for a different audience or evidence type.
    pub fn evidence<'a, T: Any>(&self, caller: &'a Caller) -> Result<&'a T, IdentityError> {
        if !self.0.matches(&caller.audience) {
            return Err(IdentityError::NotAdmitted);
        }
        caller
            .evidence
            .downcast_ref()
            .ok_or(IdentityError::NotAdmitted)
    }
}

/// A gate selected by the calling module, never by an input header.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AdmissionTarget {
    /// Existing workshop/Filament inventory admission; an open Guest may monitor.
    Inventory,
    /// A personal area such as Projects; never admits a Guest.
    Profile,
    /// Filament integration-client management; requires sign-in policy and Admin.
    FilamentClients,
}

/// Result of an admission check, not input to a permission check.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Admission {
    Guest,
    Profile(ProfileId),
}

/// Workshop permission to recheck against current Host state.
/// The receiving module supplies resource facts from the authoritative owner,
/// never the request body; local resource policy is checked separately.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    ViewWorkshop,
    ViewProduction,
    MaintainInventory,
    Submit,
    Assign { machine: MachineId },
    Personal { owner: ProfileId },
    ManageRequest { submitter: ProfileId },
    Operate { machine: MachineId, job: JobControl },
    Administer,
}

/// Work on the machine, established by its owner, not the caller.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JobControl {
    Idle,
    SubmittedBy(ProfileId),
    Observed,
}

/// Host decisions that a caller handles differently.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum IdentityError {
    #[error("the caller is not admitted")]
    NotAdmitted,
    #[error("the caller is not permitted to perform the operation")]
    Forbidden,
    #[error("the host cannot verify the caller or permission")]
    Unavailable,
}

/// Host interface bound to one registered caller audience by the release.
pub trait Identity: Send + Sync {
    /// Verify the request context and current admission. A stale profile proof
    /// is not silently converted to a Guest; an outage is not open mode.
    ///
    /// # Errors
    /// Rejects invalid admission, forbidden targets and unavailable verification.
    fn admit<'a>(
        &'a self,
        caller: &'a Caller,
        target: AdmissionTarget,
    ) -> Pin<Box<dyn Future<Output = Result<Admission, IdentityError>> + Send + 'a>>;

    /// Check current admission, credential validity and workshop permission.
    /// Success is a decision for this check, not a lease through a separate
    /// commit or a start authorization.
    ///
    /// # Errors
    /// Returns `NotAdmitted`, `Forbidden` or `Unavailable` without granting access.
    fn authorize<'a>(
        &'a self,
        caller: &'a Caller,
        action: Action,
    ) -> Pin<Box<dyn Future<Output = Result<Admission, IdentityError>> + Send + 'a>>;
}
