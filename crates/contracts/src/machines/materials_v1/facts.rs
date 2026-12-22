use std::num::NonZeroU64;

use chrono::{DateTime, Utc};

use super::{CelsiusSetPoint, Cursor, Position, ReadError, ReplayWindow, ReportedTag};
use crate::ids::uuid_id;
use crate::machines::MachineId;
use crate::machines::replay_v1::check_page;

uuid_id!(
    /// One observed occupancy event, not a reusable slot identity.
    OccupancyId
);
uuid_id!(
    /// An observed AMS drying run.
    DryingRunId
);
uuid_id!(
    /// One occupant's observed interval in a drying run (one `ams_drying_spots` row).
    DryingIntervalId
);

/// A retained slot observation. It can revise, but never change its identity
/// into another slot or occupant. A subsequent move gets a new observation ID.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OccupancyRevision {
    pub id: OccupancyId,
    pub revision: NonZeroU64,
    pub machine: MachineId,
    pub position: Position,
    pub observed_at: DateTime<Utc>,
    pub state: Occupancy,
}

/// Machine evidence, not the placement that Filament ultimately records.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Occupancy {
    Detached,
    Unreported,
    Empty,
    Loaded { tag: Option<ReportedTag> },
}

/// Full evidence for one occupant interval, including as it closes or is revised.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AmsDryingInterval {
    pub id: DryingIntervalId,
    pub revision: NonZeroU64,
    pub run: DryingRunId,
    /// Machine where this was observed, even if it is later removed.
    pub machine: MachineId,
    pub position: Position,
    pub unit_name: String,
    pub tag: Option<ReportedTag>,
    pub present_from: DateTime<Utc>,
    pub state: DryingState,
    /// Reported positive set point in Celsius, not measured air temperature.
    pub target_celsius: Option<CelsiusSetPoint>,
}

/// End evidence, not an estimate of time from an unobserved period.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DryingState {
    Open,
    EndedAt(DateTime<Utc>),
    /// The owner cannot establish continued participation after this observation.
    UncertainAfter(DateTime<Utc>),
}

/// Ordered Machines facts for the Filament receiver.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MaterialFact {
    Occupancy(OccupancyRevision),
    AmsDrying(AmsDryingInterval),
}

/// One decoded and versioned row from the Machines persistence adapter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommittedChange {
    pub position: u64,
    pub record_version: u16,
    pub fact: MaterialFact,
}

/// One validated page of retained material facts. Other Machines feeds use
/// separate source IDs even when they belong to the same installation.
#[derive(Debug, PartialEq, Eq)]
pub struct ChangePage {
    changes: Vec<CommittedChange>,
    next: Cursor,
    more: bool,
}

impl ChangePage {
    /// Validate the complete page against the retained window. An adapter that
    /// cannot decode a record version returns an error without skipping the row.
    ///
    /// # Errors
    /// Returns a replay error for expired, divergent, unsupported or inconsistent history.
    pub fn from_committed(
        window: ReplayWindow,
        after: Option<Cursor>,
        changes: Vec<CommittedChange>,
    ) -> Result<Self, ReadError> {
        let next = check_page(
            window,
            after,
            changes.iter().map(|row| (row.position, row.record_version)),
        )?;
        Ok(Self {
            changes,
            next,
            more: next.position < window.tail,
        })
    }

    /// Rows ordered by owner commit, not observation time.
    pub fn changes(&self) -> &[CommittedChange] {
        &self.changes
    }

    /// Last delivered position, or the submitted checkpoint for an empty page.
    /// An empty first read returns position zero with the feed's history.
    pub fn next(&self) -> Cursor {
        self.next
    }

    /// Whether this snapshot has another page.
    pub fn more(&self) -> bool {
        self.more
    }
}
