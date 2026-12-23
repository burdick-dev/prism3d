//! Conditional machine-side placement evidence for Filament and current
//! readiness reads for Production. Neither port grants a device command.

mod placement;
mod production;

use std::time::{Duration, Instant};

pub use placement::{
    FilamentPlacementGrant, MachinesPlacementAccess, PlacementCheck, PlacementError, PlacementHold,
    PlacementOperation, PlacementReader, PlacementReport, PlacementRequirement, PlacementReview,
    PlacementRevision, PlacementSnapshot, PlacementState, PlacementTarget, bind_filament_placement,
};
pub use production::{
    BedRevision, LiveChecks, LiveContext, LivePreflight, MachineModel, MachineReadinessReader,
    MachinesReadinessAccess, MoonrakerChecks, PREFLIGHT_TIMEOUT, PreflightRequest,
    ProductionReadinessGrant, ReadinessBlocker, ReadinessError, ReadinessGate, ReadinessOperation,
    ReservationConnection, ReservationFacts, ReservationReadiness, U1Checks,
    bind_production_readiness,
};

/// Version of the two read-only ports, independent of the dispatch interfaces.
pub const VERSION: u16 = 1;

/// A half-open, monotonic process-local interval. Not a persisted timestamp.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Window {
    since: Instant,
    until: Instant,
}

impl Window {
    fn capped(since: Instant, max_age: Duration) -> Option<Self> {
        Some(Self {
            since,
            until: since.checked_add(max_age)?,
        })
    }

    fn includes(self, now: Instant) -> bool {
        self.since <= now && now < self.until
    }
}
