//! Host deployment policy for Filament's public integration API, not client authorization.

use std::future::Future;
use std::pin::Pin;

use crate::binding::Binding;

/// Version of the in-process interface.
pub const VERSION: u16 = 1;

/// Permission to ask only for the public Filament API policy decision.
pub struct FilamentAccessGrant(Binding);

/// Host's verifier for one registered policy consumer.
pub struct FilamentAccess(Binding);

/// Wire the gate only when the public Filament API is part of the release.
#[must_use]
pub fn bind_filament_access() -> (FilamentAccessGrant, FilamentAccess) {
    let binding = Binding::new();
    (
        FilamentAccessGrant(binding.clone()),
        FilamentAccess(binding),
    )
}

impl FilamentAccess {
    /// Verify the grant without consulting or disclosing Host policy.
    ///
    /// # Errors
    /// Returns `Forbidden` for a different registration.
    pub fn authorize(&self, grant: &FilamentAccessGrant) -> Result<(), FilamentAccessError> {
        if self.0.matches(&grant.0) {
            Ok(())
        } else {
            Err(FilamentAccessError::Forbidden)
        }
    }
}

/// Whether policy allows Filament to offer its public API, including token issuance.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PublicApiPolicy {
    /// Sign-in is required by the installation. Filament still authenticates
    /// the integration client and checks its operation and scopes.
    Offered,
    /// The installation is open. Refuse the public API without deleting clients.
    NotOffered,
}

/// An unverifiable gate never permits public API access.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum FilamentAccessError {
    #[error("the caller has no access to the Filament public API policy")]
    Forbidden,
    #[error("the host cannot verify current Filament public API policy")]
    Unavailable,
}

/// Read-only gate, separate from the human `identity_v1` client management target.
pub trait FilamentPublicApi: Send + Sync {
    /// Read current deployment policy. Verified Supervisor ingress deployments
    /// require human sign-in by construction; the optional private integration
    /// listener still has to be selected by the release. No session, human role,
    /// client credential or Spoolman allowlist is supplied or returned.
    ///
    /// # Errors
    /// Returns `Forbidden` for an unregistered grant or `Unavailable` when the
    /// installed policy cannot be verified. Do not cache an `Offered` decision.
    fn public_api_policy<'a>(
        &'a self,
        grant: &'a FilamentAccessGrant,
    ) -> Pin<Box<dyn Future<Output = Result<PublicApiPolicy, FilamentAccessError>> + Send + 'a>>;
}
