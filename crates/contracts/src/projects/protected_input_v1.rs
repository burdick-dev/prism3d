//! Projects resolves and protects exact inputs. These ports do not submit,
//! dispatch, read arbitrary objects, or authorize anyone to operate a machine.

mod authority;
mod input;
mod retention;

use std::future::Future;
use std::pin::Pin;

use crate::host::identity_v1::Caller;

pub use authority::{
    AssociationGrant, ProductionInputGrant, ProductionRecoveryGrant, ProjectsAccess,
    bind_projects_input,
};
pub use input::{
    ArtifactId, BoundInput, ByteCount, InputFormat, InputSelection, Original, OriginalId, Plate,
    ProjectId, ProjectsHistory, RestoreGeneration, RevisionId, Sha256Digest, Source, StoreId,
};
pub use retention::{
    ExecutionHold, ExecutionId, ExecutionState, Hold, HoldId, HoldStatus, RecordedInput, RequestId,
    RequestState, VerifiedExecution,
};

/// Version of this in-process interface.
pub const VERSION: u16 = 1;

/// A refusal does not release holds or authorize a start.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum InputError {
    #[error("the release grant or current caller is not authorized")]
    Forbidden,
    #[error("Projects or evidence needed to decide is unavailable")]
    Unavailable,
    #[error("the immutable input is missing or no longer eligible")]
    InputMissing,
    #[error("this selection, size or format is not supported")]
    UnsupportedInput,
    #[error("the obligation does not match its saved binding or state")]
    Conflict,
    #[error("the original cannot be verified against its saved descriptor")]
    OriginalUnverified,
    #[error("the hold belongs to another store or restore generation")]
    HistoryChanged,
}

/// Object-safe asynchronous operation of a release-wired port.
pub type Operation<'a, T> = Pin<Box<dyn Future<Output = Result<T, InputError>> + Send + 'a>>;

/// Acquire a request and, if supplied, a separate execution obligation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Preparation {
    pub input: BoundInput,
    pub request: RequestId,
    pub execution: Option<ExecutionId>,
}

impl Preparation {
    /// Exact request to acquire, or to look up if the reply was lost.
    pub fn request_hold(self) -> Hold {
        Hold {
            id: HoldId::Request(self.request),
            input: self.input,
        }
    }

    /// Independent execution to acquire or look up, if requested.
    pub fn execution_hold(self) -> Option<ExecutionHold> {
        self.execution.map(|execution| ExecutionHold {
            request: self.request,
            execution,
            input: self.input,
        })
    }
}

/// Owner status after atomic acquisition or an identical retry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Prepared {
    pub request: RequestState,
    pub execution: Option<ExecutionState>,
}

/// New work requires both the assigned Production grant and a Host caller for
/// Projects' audience. The adapter rechecks current workshop and Projects
/// policy; a profile UUID or an existing hold is not the human proof.
pub trait ProtectedInput: Send + Sync {
    /// Resolve one exact authorized original and selected plate. This does not
    /// create a hold or reserve work. Do not reveal whether unauthorized input exists.
    fn resolve<'a>(
        &'a self,
        grant: &'a ProductionInputGrant,
        caller: &'a Caller,
        selection: InputSelection,
    ) -> Operation<'a, BoundInput>;

    /// Revalidate the exact original and acquire the request and optional
    /// execution together in Projects' local transaction. Identical retries return
    /// persisted status (even after release); a changed binding never retargets.
    fn prepare<'a>(
        &'a self,
        grant: &'a ProductionInputGrant,
        caller: &'a Caller,
        preparation: Preparation,
    ) -> Operation<'a, Prepared>;

    /// Recheck the exact protected execution, its original and both policies.
    /// This returns no bytes, changes no protection and authorizes no start.
    fn check<'a>(
        &'a self,
        grant: &'a ProductionInputGrant,
        caller: &'a Caller,
        execution: ExecutionHold,
    ) -> Operation<'a, ()>;

    /// Open the exact verified original for an authorized protected execution.
    /// No rebuilt ZIP, current revision, loose path or arbitrary object read.
    /// The adapter keeps the object pinned for the stream's lifetime.
    fn open_original<'a>(
        &'a self,
        grant: &'a ProductionInputGrant,
        caller: &'a Caller,
        execution: ExecutionHold,
    ) -> Operation<'a, Box<dyn OriginalReader>>;

    /// Mark an execution live before an attempt can become possible. The adapter
    /// rechecks the exact binding and current authorization. This does not
    /// claim a machine, start a job or mint any dispatch authority.
    fn protect_execution<'a>(
        &'a self,
        grant: &'a ProductionInputGrant,
        caller: &'a Caller,
        execution: ExecutionHold,
    ) -> Operation<'a, ExecutionState>;
}

/// Byte stream for the authorized immutable original. An error or incomplete
/// stream is not a usable handoff. Dropping it drops only the reader pin.
pub trait OriginalReader: Send {
    /// Return the number of bytes copied into a nonempty buffer, or zero only
    /// at verified EOF. Never return more bytes than the buffer can hold.
    fn read<'a>(&'a mut self, buffer: &'a mut [u8]) -> Operation<'a, usize>;
}

/// Only the registered workflow can look up existing obligations, without a
/// human session. This port returns status, not a file or a new reservation.
pub trait Retention: Send + Sync {
    /// `Ok(None)` requires verified same-history absence, not an outage, lost
    /// receipt, conflicting binding or restore mismatch.
    fn status<'a>(
        &'a self,
        grant: &'a ProductionRecoveryGrant,
        hold: Hold,
    ) -> Operation<'a, Option<HoldStatus>>;

    /// Reconcile only an existing exact obligation against durable owner facts.
    /// Calling this function asserts no outcome. Unproven closure does not
    /// release the hold; a request cannot release its independent executions.
    fn reconcile<'a>(
        &'a self,
        grant: &'a ProductionRecoveryGrant,
        hold: Hold,
    ) -> Operation<'a, HoldStatus>;

    /// Apply a verified association replayed by Projects' registered Machines
    /// history consumer. Deduplicate in the same transaction as retention.
    /// Cannot resolve new input, read its bytes, or grant start authority.
    fn retain_recorded<'a>(
        &'a self,
        grant: &'a AssociationGrant,
        association: RecordedInput,
    ) -> Operation<'a, ExecutionState>;
}

/// Preparation-only interface for an owner that does not provide execution
/// operations. The same caller, grant and exact-input rules as
/// [`ProtectedInput`] apply.
pub trait InputPreparation: Send + Sync {
    /// Resolve an exact input as in [`ProtectedInput::resolve`].
    fn resolve<'a>(
        &'a self,
        grant: &'a ProductionInputGrant,
        caller: &'a Caller,
        selection: InputSelection,
    ) -> Operation<'a, BoundInput>;

    /// Acquire the exact obligations as in [`ProtectedInput::prepare`].
    fn prepare<'a>(
        &'a self,
        grant: &'a ProductionInputGrant,
        caller: &'a Caller,
        preparation: Preparation,
    ) -> Operation<'a, Prepared>;
}

/// Read-only interface for exact existing obligations, without a human session
/// or reconciliation authority.
pub trait HoldStatusReader: Send + Sync {
    /// Read committed status as in [`Retention::status`].
    fn status<'a>(
        &'a self,
        grant: &'a ProductionRecoveryGrant,
        hold: Hold,
    ) -> Operation<'a, Option<HoldStatus>>;
}
