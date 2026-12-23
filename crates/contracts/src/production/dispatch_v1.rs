//! Production owns the exact reservation and confirmed instruction. Neither
//! durable value confers a live grant or authorizes an equipment operation.

mod authority;

use std::future::Future;
use std::num::NonZeroU32;
use std::pin::Pin;

use crate::host::production_access_v1::RecordedSubmitter;
use crate::ids::uuid_id;
use crate::machines::dispatch_v1::{DispatchBinding, HistoryGeneration, ProductionStoreId};
use crate::machines::readiness_v1::BedRevision;
use crate::projects::protected_input_v1::Hold;

pub use authority::{
    MachinesReservationGrant, ProjectsClosureGrant, ReservationAccess, bind_machines_reservation,
    bind_projects_closure,
};

pub const VERSION: u16 = 1;

uuid_id!(
    /// The revision of one exclusive queue reservation. Changes on reassignment.
    ReservationRevision
);
uuid_id!(
    /// The verified Machines transfer, not a wire name or a storage key.
    TransferId
);
uuid_id!(
    /// The one answered on-site review before the separate confirmation.
    BedReviewId
);

/// Compare a reservation with the exact revision confirmed for this execution.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReservationVersion {
    pub history: HistoryGeneration,
    pub revision: ReservationRevision,
}

/// Capability of a physical machine. Exclusivity is on the machine, not this key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Capability {
    Fdm,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum U1Surface {
    TexturedPei,
    SmoothPei,
    GraphicEffect,
}

/// The supported direct mapping. The same zero-based index identifies the
/// requested logical tool and the physical head; no remapping is supported.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct U1Mapping {
    pub tool: u8,
    pub nozzle_microns: NonZeroU32,
    pub material: String,
    pub surface: U1Surface,
}

/// Production's complete persisted decision. `binding.execution` includes
/// the exact Projects original, digest, size, source and selected plate.
/// The journal is neither a byte source nor authority for a new start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfirmedDispatch {
    pub binding: DispatchBinding,
    pub submitter: RecordedSubmitter,
    pub reservation: ReservationVersion,
    pub capability: Capability,
    pub transfer: TransferId,
    pub review: BedReviewId,
    pub bed_revision: BedRevision,
    pub mapping: U1Mapping,
}

impl ConfirmedDispatch {
    /// Production store for the immutable confirmation and its reservation.
    pub fn store(&self) -> ProductionStoreId {
        self.binding.production
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum JournalError {
    #[error("the caller is not registered for this Production store")]
    Forbidden,
    #[error("the exact reservation or obligation differs from the journal")]
    Conflict,
    #[error("current Production evidence or ordering could not be established")]
    Unavailable,
    #[error("the Production generation changed or lacks intact coverage")]
    HistoryUnverifiable,
}

pub type Operation<'a, T> = Pin<Box<dyn Future<Output = Result<T, JournalError>> + Send + 'a>>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReservationState {
    Current,
    Closed,
}

/// Production answers the reservation gate under the release's final writer
/// fence. This port cannot acquire new work, cancel, or commit Machine state.
pub trait ReservationReader: Send + Sync {
    /// Validate store/generation, exact instruction and reservation, target,
    /// and cancellation state. `Current` is local evidence, not a grant or
    /// independent proof that it stays current after the fence is released.
    fn reservation<'a>(
        &'a self,
        grant: &'a MachinesReservationGrant,
        instruction: &'a ConfirmedDispatch,
    ) -> Operation<'a, ReservationState>;
}

/// Exact Production obligation. An opaque generation fences divergent restore.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClosureQuery {
    pub store: ProductionStoreId,
    pub history: HistoryGeneration,
    pub hold: Hold,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkflowState {
    Open,
    Closed,
}

/// Production supplies closure of its own workflow, not terminal equipment
/// evidence or permission for Projects to reclaim an execution's bytes.
pub trait WorkflowClosureReader: Send + Sync {
    /// Never convert an old generation or an unknown obligation to `Closed`.
    /// The closure must match this hold and remain durable for as long as
    /// Projects can need it. An exact request closure does not close its jobs.
    fn closure<'a>(
        &'a self,
        grant: &'a ProjectsClosureGrant,
        query: ClosureQuery,
    ) -> Operation<'a, WorkflowState>;
}
