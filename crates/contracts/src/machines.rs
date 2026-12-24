//! Contracts provided by the owner of machine connections and observed jobs.

use std::num::NonZeroU32;
use std::str::FromStr;

use crate::ids::uuid_id;

mod replay_v1;
mod units_v1;

pub mod dispatch_v1;
pub mod materials_v1;
pub mod print_records_v1;
pub mod protected_dispatch_v1;
pub mod readiness_v1;
pub mod usage_v1;

uuid_id!(
    /// Stable Machines record for a physical machine; not an address or display name.
    MachineId
);
uuid_id!(
    /// Stable Machines job record, not a Production job or printer-supplied ID.
    JobId
);

/// Opaque machine-local holder key. The same port may mount different units.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HolderKey(String);

/// Manufacturer-reported AMS identity. Filament may follow it across ports.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AmsSerial(String);

/// Reported key or serial cannot identify anything.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("empty holder key or AMS serial")]
pub struct EmptyPositionIdentifier;

impl FromStr for HolderKey {
    type Err = EmptyPositionIdentifier;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        identifier(value).map(Self)
    }
}

impl TryFrom<&str> for HolderKey {
    type Error = EmptyPositionIdentifier;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        value.parse()
    }
}

impl AsRef<str> for HolderKey {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

impl FromStr for AmsSerial {
    type Err = EmptyPositionIdentifier;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        identifier(value).map(Self)
    }
}

impl TryFrom<&str> for AmsSerial {
    type Error = EmptyPositionIdentifier;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        value.parse()
    }
}

impl AsRef<str> for AmsSerial {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

fn identifier(value: &str) -> Result<String, EmptyPositionIdentifier> {
    if value.trim().is_empty() {
        Err(EmptyPositionIdentifier)
    } else {
        Ok(value.to_owned())
    }
}

/// Recorded position on a specific machine. External holders also use one-based slots.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Position {
    pub holder: HolderKey,
    pub unit_serial: Option<AmsSerial>,
    pub slot: NonZeroU32,
}

/// The tag kind and value the equipment reported, not an inventory spool ID.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReportedTag {
    pub kind: String,
    pub value: String,
}
