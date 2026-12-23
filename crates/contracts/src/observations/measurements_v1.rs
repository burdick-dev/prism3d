//! Normalized measurements and explicit outages. No discovery or control.

use std::{future::Future, pin::Pin};

use chrono::{DateTime, Utc};

use crate::ids::uuid_id;

mod authority;
mod history;
mod replay;

pub use authority::{
    BindingRevision, BindingScope, HistoryAccess, HistoryGrant, HistoryIssuer, PlaceId,
    ProducerAccess, ProducerGrant, ReadPurpose, Resource, ResourceOwner, bind_producer,
    bind_reader,
};
pub use history::{
    CoverageGap, GapReason, HistoryPoint, HistoryReader, HistorySlice, Latest, ReadError, Summary,
    TimeRange,
};
pub use replay::{
    CommittedInput, Cursor, HistoryId, ReplayError, ReplayPage, ReplayReader, ReplayWindow,
    Timeline,
};

/// Version of this in-process interface and its recovery records.
pub const VERSION: u16 = 1;

uuid_id!(
    /// Stable identity of the configured measurement source.
    SourceId
);
uuid_id!(
    /// Incarnation of a source's device namespace.
    SourceGeneration
);
uuid_id!(
    /// Stable device identity within the source generation.
    DeviceId
);
uuid_id!(
    /// Disambiguates channels with the same capability on one device.
    ChannelId
);
uuid_id!(
    /// Producer-assigned immutable input identity within one series.
    ObservationId
);

/// One series regardless of how many resources bind it. IDs are normalized,
/// not labels, provider entity names, connection configuration or credentials.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Series {
    pub source: SourceId,
    pub generation: SourceGeneration,
    pub device: DeviceId,
    pub capability: Capability,
    pub channel: ChannelId,
}

/// Measurement kind, independent of the channel's label.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Capability {
    Temperature,
    RelativeHumidity,
    FanSpeed,
    Power,
    Energy,
}

/// Units used at the normalized measurement boundary.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unit {
    Celsius,
    Percent,
    Watts,
    KilowattHours,
}

impl Capability {
    /// The unit for both the measured value and its optional target.
    /// Percent uses the 0–100 scale.
    #[must_use]
    pub fn unit(self) -> Unit {
        match self {
            Self::Temperature => Unit::Celsius,
            Self::RelativeHumidity | Self::FanSpeed => Unit::Percent,
            Self::Power => Unit::Watts,
            Self::Energy => Unit::KilowattHours,
        }
    }
}

/// Rejects NaN and infinities before they can enter history or retry equality.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Finite(f64);

impl Finite {
    /// Preserve a finite reading, target, or statistic without truncation.
    #[must_use]
    pub fn new(value: f64) -> Option<Self> {
        value.is_finite().then_some(Self(value))
    }

    /// Return the finite value in its surrounding measurement's unit.
    #[must_use]
    pub fn get(self) -> f64 {
        self.0
    }
}

/// Whether a numeric observation is measured or estimated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Quality {
    Measured,
    Estimated,
}

/// Sensor evidence, including a durable unavailability marker.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Reading {
    Available {
        value: Finite,
        target: Option<Finite>,
        quality: Quality,
    },
    /// An observed outage, never a numeric sample or a target update.
    Unavailable,
}

/// An immutable input identified within its exact series.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Observation {
    pub series: Series,
    pub id: ObservationId,
    /// Time of the observation, not arrival or replay order.
    pub observed_at: DateTime<Utc>,
    pub reading: Reading,
}

impl Observation {
    /// Check a retry against evidence retained under this exact series and ID.
    /// The owner must establish that evidence before calling this method.
    ///
    /// # Errors
    /// `Conflict` if any identity or evidence differs.
    pub fn check_retry(self, committed: Self) -> Result<WriteOutcome, WriteError> {
        if self != committed {
            return Err(WriteError::Conflict);
        }
        Ok(WriteOutcome::Duplicate)
    }
}

/// Durable acknowledgment of a new input or a retry of the same input.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WriteOutcome {
    Committed,
    Duplicate,
}

/// Refusal to accept a measurement as a new or already committed input.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum WriteError {
    #[error("the producer is not assigned to this series")]
    Forbidden,
    #[error("the assigned source generation is no longer current")]
    StaleSource,
    #[error("Observations cannot verify or commit the input")]
    Unavailable,
    #[error("the observation identity already represents different evidence")]
    Conflict,
    #[error("the observation's identity history cannot be verified")]
    IdentityUnverifiable,
}

/// The Observations submission port held by registered producers.
pub trait MeasurementWriter: Send + Sync {
    /// Verify the registered assignment, then fence the current source through
    /// acceptance. Identical retries never get a second replay position; a
    /// conflict cannot rewrite the earlier detector input.
    ///
    /// # Errors
    /// Returns a typed refusal for unauthorized, stale, conflicting or
    /// unverifiable inputs, or if Observations cannot commit.
    fn submit<'a>(
        &'a self,
        grant: &'a ProducerGrant,
        observation: Observation,
    ) -> Pin<Box<dyn Future<Output = Result<WriteOutcome, WriteError>> + Send + 'a>>;
}
