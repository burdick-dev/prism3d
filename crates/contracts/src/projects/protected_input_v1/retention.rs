use std::num::NonZeroU64;

use crate::ids::uuid_id;
use crate::machines::JobId;

use super::{BoundInput, InputError};

uuid_id!(
    /// Production plate request; one obligation even if it has multiple executions.
    RequestId
);
uuid_id!(
    /// One Production execution; never a Machines job or an authorization.
    ExecutionId
);

/// Durable obligation identities, separated by role.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HoldId {
    Request(RequestId),
    Execution {
        request: RequestId,
        execution: ExecutionId,
    },
}

/// Exact obligation and replay binding. A UUID by itself cannot select a hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hold {
    pub id: HoldId,
    pub input: BoundInput,
}

impl Hold {
    /// Compare an incoming retry against its persisted record. The owner must
    /// also check the current history before returning status, including absence.
    ///
    /// # Errors
    /// Returns `HistoryChanged` for a different timeline or `Conflict` for any
    /// other change, including swapping the plate or equally hashed originals.
    pub fn check_retry(self, supplied: Self) -> Result<(), InputError> {
        supplied.input.check_history(self.input.history)?;
        if self != supplied {
            Err(InputError::Conflict)
        } else {
            Ok(())
        }
    }
}

/// Exact existing execution for operations that cannot act on a request alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExecutionHold {
    pub request: RequestId,
    pub execution: ExecutionId,
    pub input: BoundInput,
}

impl From<ExecutionHold> for Hold {
    fn from(value: ExecutionHold) -> Self {
        Self {
            id: HoldId::Execution {
                request: value.request,
                execution: value.execution,
            },
            input: value.input,
        }
    }
}

/// A request protects bytes until the owner verifies its closure; closing it
/// does not change any execution obligation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RequestState {
    Pending,
    Released,
}

/// State of one execution's input protection, not the machine outcome.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExecutionState {
    Pending,
    Live,
    Uncertain,
    AwaitingAssociation,
    Released,
    Printed,
}

/// Facts verified by Projects' adapter against the exact durable binding and
/// trusted owner history. This enum is not evidence when supplied by a caller.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VerifiedExecution {
    /// The authorized workflow reserved input before a start could be attempted.
    Protect,
    /// A start remains possible and cannot yet be reconciled.
    PossibleStart,
    /// Physical outcome is resolved but the print record/association is not.
    AssociationPending,
    /// Workflow is closed and authoritative reconciliation proves no print
    /// record can still require these bytes. Not inferred from elapsed time.
    ClosedWithoutPrint,
    /// A committed print was verified against this exact original and plate.
    Recorded,
}

impl ExecutionState {
    /// Compute the next state under the local obligation lock after verifying the
    /// input and the fact. `Printed` wins even if a release was recorded first.
    ///
    /// # Errors
    /// `Conflict` for a transition that cannot follow the supplied state.
    pub fn after(self, fact: VerifiedExecution) -> Result<Self, InputError> {
        use ExecutionState as State;
        use VerifiedExecution as Fact;
        match (self, fact) {
            (_, Fact::Recorded) => Ok(State::Printed),
            (State::Printed, Fact::Protect) => Err(InputError::Conflict),
            (
                State::Printed,
                Fact::PossibleStart | Fact::AssociationPending | Fact::ClosedWithoutPrint,
            ) => Ok(State::Printed),
            (State::Pending | State::Live, Fact::Protect) => Ok(State::Live),
            (State::Live | State::Uncertain, Fact::PossibleStart) => Ok(State::Uncertain),
            (
                State::Live | State::Uncertain | State::AwaitingAssociation,
                Fact::AssociationPending,
            ) => Ok(State::AwaitingAssociation),
            (
                State::Pending
                | State::Live
                | State::Uncertain
                | State::AwaitingAssociation
                | State::Released,
                Fact::ClosedWithoutPrint,
            ) => Ok(State::Released),
            (State::Pending | State::Released, Fact::PossibleStart | Fact::AssociationPending)
            | (State::Uncertain | State::AwaitingAssociation | State::Released, Fact::Protect)
            | (State::AwaitingAssociation, Fact::PossibleStart) => Err(InputError::Conflict),
        }
    }
}

/// Status of exactly one typed obligation, with no bytes or execution authority.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HoldStatus {
    Request(RequestState),
    Execution(ExecutionState),
}

/// The association consumer projects a verified Machines owner record into
/// this shape; a printer filename, device job ID or notice is not proof.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecordedInput {
    pub print: JobId,
    pub revision: NonZeroU64,
    pub execution: ExecutionHold,
}
