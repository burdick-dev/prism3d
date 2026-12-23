use crate::{binding::Binding, ids::uuid_id};

use super::{DryerInputScope, DryerReplayError};

uuid_id!(
    /// Durable identity of the Filament detector reader in this installation.
    DryerReaderId
);

/// Proof issued to the registered Filament detector for one exact dryer scope.
/// This is process-local and cannot be persisted or derived from a checkpoint.
///
/// ```compile_fail
/// use prism3d_contracts::observations::dryer_inputs_v1::{DryerInputGrant, DryerInputScope};
/// fn claim(scope: DryerInputScope) -> DryerInputGrant { scope.into() }
/// ```
pub struct DryerInputGrant {
    binding: Binding,
    scope: DryerInputScope,
}

/// The release gives this issuer only to Filament's registered detector adapter.
pub struct DryerInputIssuer(Binding);

/// Observations' verifier for this release's Filament detector registration.
pub struct DryerInputAccess {
    binding: Binding,
    reader: DryerReaderId,
}

/// The exact scope and reader recovered after checking a grant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AuthorizedDryerInputScope {
    reader: DryerReaderId,
    scope: DryerInputScope,
}

impl AuthorizedDryerInputScope {
    /// The stable reader identity, not a runtime credential.
    #[must_use]
    pub fn reader(self) -> DryerReaderId {
        self.reader
    }

    /// The allowed binding and observation interval.
    #[must_use]
    pub fn scope(self) -> DryerInputScope {
        self.scope
    }
}

/// Create a release-local registration for the named Filament detector reader.
/// Keep the reader identity across ordinary restarts, but not the proof.
#[must_use]
pub fn bind_dryer_reader(reader: DryerReaderId) -> (DryerInputIssuer, DryerInputAccess) {
    let binding = Binding::new();
    (
        DryerInputIssuer(binding.clone()),
        DryerInputAccess { binding, reader },
    )
}

impl DryerInputIssuer {
    /// Issue for the exact scope derived from Filament's saved assignments and
    /// detector enablement, not a caller-supplied place, range or checkpoint.
    #[must_use]
    pub fn issue(&self, scope: DryerInputScope) -> DryerInputGrant {
        DryerInputGrant {
            binding: self.0.clone(),
            scope,
        }
    }
}

impl DryerInputAccess {
    /// Verify the registration before inspecting history or disclosing state.
    /// Issuance proves provenance, not that the saved scope is still current;
    /// the adapters must order scope replacement/disablement against use.
    ///
    /// # Errors
    /// `Forbidden` for a grant from another registration, even with the same ID.
    pub fn authorize(
        &self,
        grant: &DryerInputGrant,
    ) -> Result<AuthorizedDryerInputScope, DryerReplayError> {
        if !self.binding.matches(&grant.binding) {
            return Err(DryerReplayError::Forbidden);
        }
        Ok(AuthorizedDryerInputScope {
            reader: self.reader,
            scope: grant.scope,
        })
    }
}
