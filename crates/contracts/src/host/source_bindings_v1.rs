//! Owner-local Home Assistant dependency checks for Host configuration changes.

use std::future::Future;
use std::pin::Pin;

use crate::binding::Binding;
use crate::host::configuration_v1::SourceId;

/// Version of the in-process interface.
pub const VERSION: u16 = 1;

/// Process-local permission for Host to check one registered binding owner.
///
/// ```compile_fail
/// use prism3d_contracts::host::configuration_v1::SourceGrant;
/// use prism3d_contracts::host::source_bindings_v1::SourceBindingsAccess;
/// fn use_forward_grant(access: &SourceBindingsAccess, grant: &SourceGrant) {
///     let _ = access.authorize(grant);
/// }
/// ```
pub struct SourceBindingsGrant(Binding);

/// The binding owner's verifier, not an authority to add or remove bindings.
pub struct SourceBindingsAccess(Binding);

/// Create a separate pair for each registered owner. Give the grant to Host and
/// the verifier to the owner. This is independent of the forward source grant.
#[must_use]
pub fn bind_source_bindings() -> (SourceBindingsGrant, SourceBindingsAccess) {
    let binding = Binding::new();
    (
        SourceBindingsGrant(binding.clone()),
        SourceBindingsAccess(binding),
    )
}

impl SourceBindingsAccess {
    /// Check the release grant before inspecting binding records.
    ///
    /// # Errors
    /// Returns `Forbidden` for a different registration.
    pub fn authorize(&self, grant: &SourceBindingsGrant) -> Result<(), BindingReadError> {
        if self.0.matches(&grant.0) {
            Ok(())
        } else {
            Err(BindingReadError::Forbidden)
        }
    }
}

/// An owner's answer about saved bindings to the exact source identity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BindingPresence {
    /// The owner verified that no current binding references this source.
    Clear,
    /// At least one saved binding references it, even if no readings are available.
    Bound,
}

/// A failed owner check is never evidence of an empty set of bindings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum BindingReadError {
    #[error("the caller has no access to this owner's source bindings")]
    Forbidden,
    #[error("the owner cannot verify its bindings")]
    Unavailable,
}

/// Reverse port implemented by each installed binding owner.
pub trait SourceBindings: Send + Sync {
    /// Read from the owner's current, reconciled state for the exact source.
    /// The Host already holds its exclusive source fence. This check must not
    /// call back into Host, acquire the source fence, or perform provider I/O.
    /// Return no binding IDs, counts, settings, or device details.
    ///
    /// # Errors
    /// Rejects a foreign grant before inspecting state. A failed read, timeout
    /// or unreconciled restore is `Unavailable`, not `Clear`.
    fn binding_presence<'a>(
        &'a self,
        grant: &'a SourceBindingsGrant,
        source: SourceId,
    ) -> Pin<Box<dyn Future<Output = Result<BindingPresence, BindingReadError>> + Send + 'a>>;
}

/// The existing owners whose binding constraints Host enforces.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BindingOwner {
    /// Printer power bindings, including metering without a switch.
    Machines,
    /// Place climate and dryer meter bindings.
    Filament,
}

/// A mutation of an existing manually configured source.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceChange {
    /// Same address; preserve source identity, not the old revision or readings.
    RotateCredentials,
    /// New address and new source identity.
    Replace,
    /// Disconnect this source without removing the consumer's bindings.
    Remove,
}

/// One reverse port selected by release composition, not by a caller or SQL probe.
pub enum BindingCheck<'a> {
    /// That binding owner is not installed in this release.
    Omitted,
    /// An installed owner; keep it registered during an outage.
    Installed {
        port: &'a dyn SourceBindings,
        grant: &'a SourceBindingsGrant,
    },
}

impl BindingCheck<'_> {
    async fn check(self, owner: BindingOwner, source: SourceId) -> Result<(), SourceChangeError> {
        match self {
            Self::Omitted => Ok(()),
            Self::Installed { port, grant } => match port.binding_presence(grant, source).await {
                Ok(BindingPresence::Clear) => Ok(()),
                Ok(BindingPresence::Bound) => Err(SourceChangeError::Bound(owner)),
                Err(error) => Err(SourceChangeError::Unverified { owner, error }),
            },
        }
    }
}

/// Reverse checks for the owners selected by the release.
pub struct SourceBindingChecks<'a> {
    pub machines: BindingCheck<'a>,
    pub filament: BindingCheck<'a>,
}

/// Why Host may not proceed with this source change.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum SourceChangeError {
    #[error("{0:?} still has bindings for the current source")]
    Bound(BindingOwner),
    #[error("could not verify {owner:?} bindings for the current source")]
    Unverified {
        owner: BindingOwner,
        #[source]
        error: BindingReadError,
    },
}

impl SourceBindingChecks<'_> {
    /// Check only the binding constraints for this change. Host must already
    /// have checked Admin and the expected source version, and must hold the
    /// exclusive side of the `configuration_v1` fence through this call and
    /// its local commit. Success is not reusable outside that fence.
    ///
    /// Machines blocks replacement and removal. Filament blocks removal; on
    /// replacement its old bindings remain stale and must not receive readings
    /// from the new source. Credential rotation does not detach either binding.
    ///
    /// # Errors
    /// Returns the blocking owner or the failed check; neither permits a change.
    pub async fn check(
        self,
        source: SourceId,
        change: SourceChange,
    ) -> Result<(), SourceChangeError> {
        match change {
            SourceChange::RotateCredentials => Ok(()),
            SourceChange::Replace => self.machines.check(BindingOwner::Machines, source).await,
            SourceChange::Remove => {
                self.machines.check(BindingOwner::Machines, source).await?;
                self.filament.check(BindingOwner::Filament, source).await
            }
        }
    }
}
