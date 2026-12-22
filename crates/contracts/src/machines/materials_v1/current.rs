use std::num::NonZeroU32;

use chrono::{DateTime, Utc};

use super::{AmsSerial, HolderKey, ReportedTag};
use crate::machines::{JobId, MachineId};

/// Known FDM machine and its last recorded facts, in a consistent owner snapshot.
#[derive(Debug, Clone, PartialEq)]
pub struct CurrentMachine {
    pub id: MachineId,
    pub name: String,
    pub model: Option<String>,
    pub availability: Availability,
    /// Active print indication for display, not a check that the machine is idle.
    pub active_print: Option<ActivePrint>,
    pub holders: Vec<FdmHolder>,
}

/// Link to equipment, not availability of the Machines owner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Availability {
    Online,
    Offline,
    Unknown,
}

/// A job is printing or paused, according to the last status used by Places.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActivePrint {
    Printing,
    Paused,
}

/// Where the machine can hold material. AMS identity uses serial when known;
/// a port key is machine-local and can be reused by different AMS units.
#[derive(Debug, Clone, PartialEq)]
pub struct FdmHolder {
    /// Use with its machine and the observed serial, never its display name.
    pub key: HolderKey,
    pub kind: HolderKind,
    pub presence: HolderPresence,
    pub slots: Vec<ReportedSlot>,
}

/// Enough metadata to reconcile Filament's physical places and their labels.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HolderKind {
    Ams {
        /// Machine-local port, as used to match an AMS whose serial is missing.
        port: u32,
        serial: Option<AmsSerial>,
        model: Option<String>,
        positions: NonZeroU32,
    },
    External {
        label: Option<String>,
    },
}

/// Attached, previously known, or a manual-holder fallback with no report.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HolderPresence {
    Attached,
    Detached,
    AssumedExternal,
}

/// Last slot facts, not proof of what is physically there now.
#[derive(Debug, Clone, PartialEq)]
pub struct ReportedSlot {
    pub position: NonZeroU32,
    pub note: Option<String>,
    pub report: SlotReport,
}

/// Unreported is not empty. A loaded position need not have a readable tag.
#[derive(Debug, Clone, PartialEq)]
pub enum SlotReport {
    Unreported,
    Empty {
        observed_at: DateTime<Utc>,
    },
    Loaded {
        observed_at: DateTime<Utc>,
        details: LoadedSlot,
    },
}

/// Machine description for display/catalog matching, never a Filament spool ID.
#[derive(Debug, Clone, PartialEq)]
pub struct LoadedSlot {
    pub tag: Option<ReportedTag>,
    pub material: Option<String>,
    pub brand: Option<String>,
    pub product: Option<String>,
    pub rgb: Option<[u8; 3]>,
    pub remaining: Option<RemainingPercent>,
}

/// Reported remaining percentage in the inclusive range 0–100.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RemainingPercent(f64);

/// Reported job completion as a fraction in the inclusive range 0–1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct JobProgress(f64);

/// A percentage or fraction is out of range or non-finite.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("reported fraction or percentage is outside its finite range")]
pub struct InvalidProportion;

impl TryFrom<f64> for RemainingPercent {
    type Error = InvalidProportion;

    fn try_from(value: f64) -> Result<Self, Self::Error> {
        proportion(value, 100.0).map(Self)
    }
}

impl From<RemainingPercent> for f64 {
    fn from(value: RemainingPercent) -> Self {
        value.0
    }
}

impl TryFrom<f64> for JobProgress {
    type Error = InvalidProportion;

    fn try_from(value: f64) -> Result<Self, Self::Error> {
        proportion(value, 1.0).map(Self)
    }
}

impl From<JobProgress> for f64 {
    fn from(value: JobProgress) -> Self {
        value.0
    }
}

fn proportion(value: f64, maximum: f64) -> Result<f64, InvalidProportion> {
    (0.0..=maximum)
        .contains(&value)
        .then_some(value)
        .ok_or(InvalidProportion)
}

/// Owner metadata used to display an existing print, not to charge inventory.
#[derive(Debug, Clone, PartialEq)]
pub struct JobSummary {
    pub id: JobId,
    pub name: Option<String>,
    pub machine_name_at_start: Option<String>,
    pub started_at: DateTime<Utc>,
    pub ended_at: Option<DateTime<Utc>>,
    pub state: JobState,
    pub reported_progress: Option<JobProgress>,
}

/// Machines' observed print state. Unknown outcome is distinct from success.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JobState {
    Printing,
    Paused,
    Finished,
    Stopped,
    Failed,
    EndedWithoutOutcome,
}
