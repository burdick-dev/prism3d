use std::num::NonZeroU32;

use chrono::{DateTime, Utc};

use super::{AmsSerial, HolderKey, JobProgress, RemainingPercent, ReportedTag};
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
        port: AmsPort,
        serial: Option<AmsSerial>,
        model: Option<String>,
        positions: NonZeroU32,
    },
    External {
        label: Option<String>,
    },
}

/// Machine-local AMS port number; port zero is valid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AmsPort(u32);

impl From<u32> for AmsPort {
    fn from(port: u32) -> Self {
        Self(port)
    }
}

impl From<AmsPort> for u32 {
    fn from(port: AmsPort) -> Self {
        port.0
    }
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
