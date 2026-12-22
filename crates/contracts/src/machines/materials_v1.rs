//! Current FDM holder reports and retained material facts for Filament.
//! This interface cannot mutate inventory, start a job or operate a device.

mod current;
mod facts;

use std::future::Future;
use std::pin::Pin;

use super::JobId;
use crate::binding::Binding;

pub use super::replay_v1::{
    Cursor, FeedId, History, HistoryGeneration, PAGE_LIMIT, ReadError, ReplayWindow, VERSION,
};
pub use super::units_v1::{
    CelsiusSetPoint, InvalidCelsiusSetPoint, InvalidProportion, JobProgress, RemainingPercent,
};
pub use super::{AmsSerial, EmptyPositionIdentifier, HolderKey, Position, ReportedTag};
pub use current::{
    ActivePrint, AmsPort, Availability, CurrentMachine, FdmHolder, HolderKind, HolderPresence,
    JobState, JobSummary, LoadedSlot, ReportedSlot, SlotReport,
};
pub use facts::{
    AmsDryingInterval, ChangePage, CommittedChange, DryingIntervalId, DryingRunId, DryingState,
    MaterialFact, Occupancy, OccupancyId, OccupancyRevision,
};

/// The release lends this background read grant only to registered Filament.
pub struct FilamentMaterialsGrant(Binding);

/// The matching verifier, retained by Machines.
pub struct MachinesMaterialsAccess(Binding);

/// Wire a new pair for the Materials v1 boundary.
#[must_use]
pub fn bind_filament_materials() -> (FilamentMaterialsGrant, MachinesMaterialsAccess) {
    let binding = Binding::new();
    (
        FilamentMaterialsGrant(binding.clone()),
        MachinesMaterialsAccess(binding),
    )
}

impl MachinesMaterialsAccess {
    /// Authorize only the matching registration before touching owner data.
    ///
    /// # Errors
    /// Returns `Forbidden` if the grant is from another binding.
    pub fn authorize(&self, grant: &FilamentMaterialsGrant) -> Result<(), ReadError> {
        if self.0.matches(&grant.0) {
            Ok(())
        } else {
            Err(ReadError::Forbidden)
        }
    }
}

/// The release wires this only if Machines is installed. An installed but
/// unverifiable owner returns `Unavailable`, not an empty snapshot or page.
pub trait MaterialsReader: Send + Sync {
    /// Read one consistent snapshot of registered FDM machines, holders and slots.
    /// This is display/reconciliation input, not a lease to save a placement.
    /// Offline equipment may have last-known data.
    ///
    /// # Errors
    /// Returns `Forbidden` or `Unavailable`.
    fn current<'a>(
        &'a self,
        grant: &'a FilamentMaterialsGrant,
    ) -> Pin<Box<dyn Future<Output = Result<Vec<CurrentMachine>, ReadError>> + Send + 'a>>;

    /// Resolve a Machines record for Filament's Recent prints by exact ID.
    /// `Ok(None)` is a missing record, not an outage. Machine deletion does not
    /// delete its retained jobs or their historical names.
    ///
    /// # Errors
    /// Returns `Forbidden` or `Unavailable`.
    fn job_summary<'a>(
        &'a self,
        grant: &'a FilamentMaterialsGrant,
        job: JobId,
    ) -> Pin<Box<dyn Future<Output = Result<Option<JobSummary>, ReadError>> + Send + 'a>>;

    /// Read ordered occupancy and drying facts since the durable checkpoint,
    /// whether or not a wake-up was delivered. `None` means the origin.
    ///
    /// # Errors
    /// Refuses unregistered access, unavailable data and unrecoverable checkpoints.
    fn read_changes<'a>(
        &'a self,
        grant: &'a FilamentMaterialsGrant,
        after: Option<Cursor>,
    ) -> Pin<Box<dyn Future<Output = Result<ChangePage, ReadError>> + Send + 'a>>;
}
