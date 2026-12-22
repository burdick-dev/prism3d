//! Identical physical position evidence is shared by both v1 material feeds.

use std::num::NonZeroU32;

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

impl TryFrom<&str> for HolderKey {
    type Error = EmptyPositionIdentifier;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        identifier(value).map(Self)
    }
}

impl AsRef<str> for HolderKey {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

impl TryFrom<&str> for AmsSerial {
    type Error = EmptyPositionIdentifier;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        identifier(value).map(Self)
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
