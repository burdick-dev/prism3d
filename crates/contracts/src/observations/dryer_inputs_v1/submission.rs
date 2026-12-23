use std::{future::Future, pin::Pin};

use crate::{
    binding::Binding,
    filament::sensor_bindings_v1::{SensorBindingGrant, SensorBindingHold, SensorSource},
};

use super::{DryerInput, DryerInputScope};

/// Write authority for a single exact scope, distinct from detector replay authority.
///
/// ```compile_fail
/// use prism3d_contracts::observations::dryer_inputs_v1::{DryerInputGrant, DryerInputWriteGrant};
/// fn turn_read_into_write(grant: DryerInputGrant) -> DryerInputWriteGrant { grant.into() }
/// ```
pub struct DryerInputWriteGrant {
    registration: Binding,
    scope: DryerInputScope,
}

/// The registered projection publisher's issuer of exact pair write grants.
pub struct DryerInputProducer {
    registration: Binding,
    assignments: Binding,
    source: SensorSource,
}

/// Observations' verifier for the registered projection publisher.
pub struct DryerInputWriteAccess {
    registration: Binding,
    assignments: Binding,
}

/// Pair the producer and verifier for the same Filament sensor-source registration.
/// Only the release wires these capabilities to the publisher and Observations.
#[must_use]
pub fn bind_dryer_writer(
    source: &SensorBindingGrant,
) -> (DryerInputProducer, DryerInputWriteAccess) {
    let registration = Binding::new();
    (
        DryerInputProducer {
            registration: registration.clone(),
            assignments: source.registration(),
            source: source.source(),
        },
        DryerInputWriteAccess {
            registration,
            assignments: source.registration(),
        },
    )
}

/// Result of accepting the new immutable pair or recognizing an exact retry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DryerWriteOutcome {
    Committed,
    Duplicate,
}

/// Failure to authorize, verify or durably accept a pair.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum DryerWriteError {
    #[error("the publisher is not authorized for the pair")]
    Forbidden,
    #[error("the assigned source generation is no longer current")]
    StaleSource,
    #[error("the exact detector binding or interval is no longer held")]
    StaleBinding,
    #[error("Observations cannot verify or commit the projection")]
    Unavailable,
    #[error("the input identity already represents different evidence")]
    Conflict,
    #[error("the input identity's acceptance history cannot be verified")]
    IdentityUnverifiable,
}

impl DryerInputProducer {
    /// Issue permission for exactly one enabled scope held through publication.
    ///
    /// # Errors
    /// Refuses a foreign hold or source, or a scope not in the held intersection.
    pub fn issue(
        &self,
        hold: &SensorBindingHold,
        scope: DryerInputScope,
    ) -> Result<DryerInputWriteGrant, DryerWriteError> {
        let power = scope.binding().power().series;
        if !hold.matches(&self.assignments)
            || (power.source, power.generation) != (self.source.id, self.source.generation)
        {
            return Err(DryerWriteError::Forbidden);
        }
        if !hold.unchanged().dryers().contains(&scope) {
            return Err(DryerWriteError::StaleBinding);
        }
        Ok(DryerInputWriteGrant {
            registration: self.registration.clone(),
            scope,
        })
    }
}

impl DryerInputWriteAccess {
    /// Check producer and exact scope before any lookup or disclosure. The adapter
    /// still needs to check the current source generation under its commit fence.
    ///
    /// # Errors
    /// Refuses another registration, out-of-scope evidence or a changed assignment.
    pub fn authorize(
        &self,
        grant: &DryerInputWriteGrant,
        hold: &SensorBindingHold,
        input: DryerInput,
    ) -> Result<(), DryerWriteError> {
        let scope = grant.scope;
        if !self.registration.matches(&grant.registration)
            || !hold.matches(&self.assignments)
            || scope.binding() != input.binding()
            || !scope.contains(input.observed_at())
        {
            return Err(DryerWriteError::Forbidden);
        }
        if !hold.unchanged().dryers().contains(&scope) {
            return Err(DryerWriteError::StaleBinding);
        }
        Ok(())
    }
}

impl DryerInput {
    /// Check a retry against the durable receipt for the exact binding and ID.
    ///
    /// # Errors
    /// `Conflict` if any evidence differs, including the outage or optional counter.
    pub fn check_retry(self, committed: Self) -> Result<DryerWriteOutcome, DryerWriteError> {
        if self != committed {
            return Err(DryerWriteError::Conflict);
        }
        Ok(DryerWriteOutcome::Duplicate)
    }
}

/// The Observations submission port for immutable, correlated dryer inputs.
pub trait DryerInputWriter: Send + Sync {
    /// Commit one validated power-driven projection, including any unavailable
    /// power and the same-projection optional counter. Keep the binding and
    /// source fenced through the actual commit, including on cancellation.
    /// An identical retry must not advance replay; do not guess that an ID is new.
    ///
    /// # Errors
    /// Refuses unauthorized, stale, conflicting or unverifiable evidence, or
    /// a projection Observations cannot durably commit.
    fn submit<'a>(
        &'a self,
        grant: &'a DryerInputWriteGrant,
        hold: &'a SensorBindingHold,
        input: DryerInput,
    ) -> Pin<Box<dyn Future<Output = Result<DryerWriteOutcome, DryerWriteError>> + Send + 'a>>;
}
