//! Committed FDM usage observations, offered by Machines to Filament.
//!
//! The usage reader cannot move a spool, operate equipment or consume a start
//! authorization. Spool attribution and inventory corrections belong to Filament.

use std::future::Future;
use std::num::NonZeroU64;
use std::pin::Pin;

use chrono::{DateTime, Utc};

use super::replay_v1::check_page;
pub use super::replay_v1::{
    Cursor, FeedId, History, HistoryGeneration, PAGE_LIMIT, ReadError, ReplayWindow, VERSION,
};
pub use super::units_v1::{InvalidPlannedGrams, InvalidProportion, PlannedGrams, RemainingPercent};
pub use super::{AmsSerial, EmptyPositionIdentifier, HolderKey, Position, ReportedTag};
use super::{JobId, MachineId};
use crate::binding::Binding;
use crate::ids::uuid_id;

uuid_id!(
    /// One logical usage fact that may be corrected without changing its identity.
    UsageFactId
);

/// One logical usage observation from a machine job. Revisions replace the
/// whole observation; they do not represent inventory deltas.
#[derive(Debug, Clone, PartialEq)]
pub struct UsageRevision {
    pub fact_id: UsageFactId,
    pub revision: NonZeroU64,
    pub machine_id: MachineId,
    pub job_id: JobId,
    pub position: Position,
    /// When the occupancy used as evidence was observed, not the commit time.
    /// Unknown time must not be replaced with the time of a current slot read.
    pub occupancy_observed_at: Option<DateTime<Utc>>,
    pub tag: Option<ReportedTag>,
    pub percentages: Option<Percentages>,
    pub planned_grams: Option<PlannedGrams>,
    pub outcome: UsageOutcome,
}

/// Percent left (0 through 100), from the same tagged occupant.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Percentages {
    pub at_start: RemainingPercent,
    pub latest: RemainingPercent,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UsageOutcome {
    InProgress,
    Finished,
    EndedWithoutSuccess,
}

/// One decoded record from the Machines adapter. Unknown versions fail the page.
#[derive(Debug, Clone, PartialEq)]
pub struct CommittedChange {
    pub position: u64,
    pub record_version: u16,
    pub usage: UsageRevision,
}

/// A validated page of usage revisions from one committed owner snapshot.
#[derive(Debug, PartialEq)]
pub struct ChangePage {
    changes: Vec<CommittedChange>,
    next: Cursor,
    more: bool,
}

impl ChangePage {
    /// Construct a page after validating its entire window and record sequence.
    ///
    /// # Errors
    /// Refuses expired, divergent, unsupported or inconsistent history.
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

    /// Rows in owner commit order.
    pub fn changes(&self) -> &[CommittedChange] {
        &self.changes
    }

    /// Checkpoint to persist with application of the last delivered row.
    /// An empty first read returns position zero with the feed's history.
    pub fn next(&self) -> Cursor {
        self.next
    }

    /// Whether this snapshot has another page.
    pub fn more(&self) -> bool {
        self.more
    }
}

/// An opaque process-local read grant. Only the release entry point hands it
/// to the registered Filament usage consumer. It must never be forwarded.
///
/// ```compile_fail
/// use prism3d_contracts::machines::usage_v1::FilamentUsageGrant;
/// let forged = FilamentUsageGrant(Default::default());
/// ```
pub struct FilamentUsageGrant(Binding);

/// The corresponding verifier held by the registered Machines owner.
pub struct MachinesUsageAccess(Binding);

/// The trusted entry point creates one pair for the Machines → Filament usage
/// binding. Creating a second pair does not grant access to the first owner.
pub fn bind_filament_usage() -> (FilamentUsageGrant, MachinesUsageAccess) {
    let binding = Binding::new();
    (
        FilamentUsageGrant(binding.clone()),
        MachinesUsageAccess(binding),
    )
}

impl MachinesUsageAccess {
    pub fn authorize(&self, grant: &FilamentUsageGrant) -> Result<(), ReadError> {
        if self.0.matches(&grant.0) {
            Ok(())
        } else {
            Err(ReadError::Forbidden)
        }
    }
}

/// `None` at composition means Machines was omitted. A registered owner which
/// cannot serve this read returns `Unavailable`, never an empty history.
pub trait UsageReader: Send + Sync {
    /// Check the binding before reading or revealing any history. `None` is
    /// the origin checkpoint, not a request to skip to the retained floor.
    fn read_changes(
        &self,
        grant: &FilamentUsageGrant,
        after: Option<Cursor>,
    ) -> Pin<Box<dyn Future<Output = Result<ChangePage, ReadError>> + Send + '_>>;
}
