//! Non-secret Home Assistant source identity for Machines and Filament.

use std::future::Future;
use std::pin::Pin;

use crate::binding::Binding;
use crate::ids::uuid_id;

/// Version of the in-process interface.
pub const VERSION: u16 = 1;

uuid_id!(
    /// Identity of one configured source. Changing address changes this ID, even
    /// if the operator later switches back. Same-address credential rotation does not.
    SourceId
);
uuid_id!(
    /// Opaque equality token refreshed on any saved connection change.
    SourceRevision
);

/// Exact source configuration used to discover the device selected for a binding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SourceVersion {
    pub source: SourceId,
    pub revision: SourceRevision,
}

/// Process-local read/hold grant for one registered consumer.
pub struct SourceGrant(Binding);

/// Verifier held only by the Host adapter.
pub struct SourceAccess(Binding);

/// The release makes one pair for each permitted consumer of source configuration.
#[must_use]
pub fn bind_source_configuration() -> (SourceGrant, SourceAccess) {
    let binding = Binding::new();
    (SourceGrant(binding.clone()), SourceAccess(binding))
}

impl SourceAccess {
    /// Verify the grant without consulting or disclosing source state.
    ///
    /// # Errors
    /// Returns `Forbidden` for a different registration.
    pub fn authorize(&self, grant: &SourceGrant) -> Result<(), SourceError> {
        if self.0.matches(&grant.0) {
            Ok(())
        } else {
            Err(SourceError::Forbidden)
        }
    }
}

/// Failure of a non-secret source read or conditional hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum SourceError {
    #[error("the caller has no access to source configuration")]
    Forbidden,
    #[error("the host cannot prove the current source")]
    Unavailable,
    #[error("the checked source was removed or changed")]
    Changed,
}

/// A hold on the validated source, not proof of human permission.
/// The adapter supplies an owned guard whose drop releases the hold.
#[must_use = "hold the source through the consumer's local commit"]
pub struct SourceHold {
    _guard: Box<dyn Send>,
}

impl SourceHold {
    /// Wrap a Host adapter's guard after it has acquired the fence and
    /// compared the exact source ID and revision inside that fence.
    pub fn from_guard(guard: impl Send + 'static) -> Self {
        Self {
            _guard: Box::new(guard),
        }
    }
}

/// Source configuration from the release-wired Host; no provider commands,
/// credentials, generic settings lookup or source writes.
pub trait SourceConfiguration: Send + Sync {
    /// `Ok(None)` means the Host is healthy and no source is configured.
    ///
    /// # Errors
    /// Refuses an unregistered grant or returns `Unavailable` when not verifiable.
    fn current_source<'a>(
        &'a self,
        grant: &'a SourceGrant,
    ) -> Pin<Box<dyn Future<Output = Result<Option<SourceVersion>, SourceError>> + Send + 'a>>;

    /// Hold the checked version stable through the caller's short owner-local
    /// binding commit. Source mutation must use the same fence. No outside I/O
    /// under the hold; drop it on commit, rollback or cancellation.
    ///
    /// # Errors
    /// Rejects unregistered callers, changed or removed sources, and unavailable fences.
    fn hold_source<'a>(
        &'a self,
        grant: &'a SourceGrant,
        expected: SourceVersion,
    ) -> Pin<Box<dyn Future<Output = Result<SourceHold, SourceError>> + Send + 'a>>;
}
