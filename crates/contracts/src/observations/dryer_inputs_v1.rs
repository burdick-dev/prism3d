//! Commit and recover the exact power and optional energy seen by one dryer detector.
//! This is not a general multi-series join, graph query, or equipment control port.

mod authority;
mod replay;
mod submission;

use chrono::{DateTime, Utc};

use crate::ids::uuid_id;

use super::measurements_v1::{BindingRevision, Capability, PlaceId, Series};

pub use authority::{
    AuthorizedDryerInputScope, DryerInputAccess, DryerInputGrant, DryerInputIssuer, DryerReaderId,
    bind_dryer_reader,
};
pub use replay::{
    CommittedDryerInput, DryerInputCursor, DryerInputPage, DryerInputReplay, DryerInputWindow,
    DryerReplayError,
};
pub use submission::{
    DryerInputProducer, DryerInputWriteAccess, DryerInputWriteGrant, DryerInputWriter,
    DryerWriteError, DryerWriteOutcome, bind_dryer_writer,
};

/// Version of this in-process contract and its recovery records.
pub const VERSION: u16 = 1;

uuid_id!(
    /// Stable identity of one captured input within its binding and installation history.
    DryerInputId
);

/// One role's saved Filament binding revision and exact normalized series.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MeterBinding {
    /// The revision of this meter assignment, not the source generation.
    pub revision: BindingRevision,
    /// The assigned source, generation, device, capability and channel.
    pub series: Series,
}

/// One dryer's required power meter and its optional cumulative-energy meter.
/// Each role keeps its own revision; the meters can be separate devices.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DryerInputBinding {
    place: PlaceId,
    power: MeterBinding,
    energy: Option<MeterBinding>,
}

/// A dryer scope does not describe a valid assignment or interval.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum DryerScopeError {
    #[error("the required meter must measure power")]
    PowerCapability,
    #[error("the optional meter must measure energy")]
    EnergyCapability,
    #[error("both meters must belong to the same source generation")]
    DifferentSource,
    #[error("the authorized observation interval is empty or inverted")]
    InvalidInterval,
}

impl DryerInputBinding {
    /// Describe the exact assigned meter roles at one place.
    ///
    /// # Errors
    /// Refuses incorrect role capabilities or meters from different source generations.
    pub fn try_new(
        place: PlaceId,
        power: MeterBinding,
        energy: Option<MeterBinding>,
    ) -> Result<Self, DryerScopeError> {
        if power.series.capability != Capability::Power {
            return Err(DryerScopeError::PowerCapability);
        }
        if let Some(energy) = energy {
            if energy.series.capability != Capability::Energy {
                return Err(DryerScopeError::EnergyCapability);
            }
            if energy.series.source != power.series.source
                || energy.series.generation != power.series.generation
            {
                return Err(DryerScopeError::DifferentSource);
            }
        }
        Ok(Self {
            place,
            power,
            energy,
        })
    }

    /// The Filament place that owns this assignment.
    #[must_use]
    pub fn place(self) -> PlaceId {
        self.place
    }

    /// The required power binding.
    #[must_use]
    pub fn power(self) -> MeterBinding {
        self.power
    }

    /// The assigned energy binding, even if a snapshot has no counter evidence.
    #[must_use]
    pub fn energy(self) -> Option<MeterBinding> {
        self.energy
    }
}

/// The exact binding and authorized half-open observation interval.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DryerInputScope {
    binding: DryerInputBinding,
    from: DateTime<Utc>,
    until: Option<DateTime<Utc>>,
}

impl DryerInputScope {
    /// Describe a binding's allowed observation interval `[from, until)`.
    /// An open end never permits observations before `from`.
    ///
    /// # Errors
    /// `InvalidInterval` if the interval is empty or inverted.
    pub fn try_new(
        binding: DryerInputBinding,
        from: DateTime<Utc>,
        until: Option<DateTime<Utc>>,
    ) -> Result<Self, DryerScopeError> {
        if until.is_some_and(|end| end <= from) {
            return Err(DryerScopeError::InvalidInterval);
        }
        Ok(Self {
            binding,
            from,
            until,
        })
    }

    /// The exact meter assignment covered by this interval.
    #[must_use]
    pub fn binding(self) -> DryerInputBinding {
        self.binding
    }

    /// The inclusive start of authorized observation time.
    #[must_use]
    pub fn from(self) -> DateTime<Utc> {
        self.from
    }

    /// The exclusive end, when the authorized interval is closed.
    #[must_use]
    pub fn until(self) -> Option<DateTime<Utc>> {
        self.until
    }

    /// Whether this interval permits evidence anchored at this observation time.
    #[must_use]
    pub fn contains(self, at: DateTime<Utc>) -> bool {
        self.from <= at && self.until.is_none_or(|end| at < end)
    }
}

/// A captured input cannot represent the supplied evidence.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum DryerInputError {
    #[error("the detector requires finite nonnegative meter values")]
    InvalidValue,
    #[error("counter evidence requires an assigned energy meter")]
    UnboundEnergy,
}

fn nonnegative(value: f64) -> Result<f64, DryerInputError> {
    if value.is_finite() && value >= 0.0 {
        Ok(value)
    } else {
        Err(DryerInputError::InvalidValue)
    }
}

/// Measured instantaneous power in watts, including zero.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Watts(f64);

impl Watts {
    /// Construct a measured power value.
    ///
    /// # Errors
    /// `InvalidValue` if negative or non-finite.
    pub fn try_new(value: f64) -> Result<Self, DryerInputError> {
        Ok(Self(nonnegative(value)?))
    }

    /// Return the measured value in watts.
    #[must_use]
    pub fn get(self) -> f64 {
        self.0
    }
}

/// Measured cumulative energy in kilowatt-hours, not a session delta or estimate.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EnergyKwh(f64);

impl EnergyKwh {
    /// Construct a measured counter value.
    ///
    /// # Errors
    /// `InvalidValue` if negative or non-finite.
    pub fn try_new(value: f64) -> Result<Self, DryerInputError> {
        Ok(Self(nonnegative(value)?))
    }

    /// Return the measured cumulative value in kilowatt-hours.
    #[must_use]
    pub fn get(self) -> f64 {
        self.0
    }
}

/// Evidence from the required power role of a captured projection.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PowerReading {
    /// A measured watt reading, which may be zero.
    Available(Watts),
    /// A captured outage or unusable power reading, never inferred standby.
    Unavailable,
}

/// One immutable, power-triggered projection. The adapter must establish both
/// roles' provenance at capture; no read-time joins to current meter state.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DryerInput {
    binding: DryerInputBinding,
    id: DryerInputId,
    observed_at: DateTime<Utc>,
    power: PowerReading,
    energy: Option<EnergyKwh>,
}

impl DryerInput {
    /// Assemble one validated projection, anchored at its power observation time.
    /// `energy` is usable counter evidence from that projection, or `None`;
    /// it must not be filled in by a later read or retry.
    ///
    /// # Errors
    /// `UnboundEnergy` if counter evidence is supplied without an energy assignment.
    pub fn try_new(
        binding: DryerInputBinding,
        id: DryerInputId,
        observed_at: DateTime<Utc>,
        power: PowerReading,
        energy: Option<EnergyKwh>,
    ) -> Result<Self, DryerInputError> {
        if energy.is_some() && binding.energy().is_none() {
            return Err(DryerInputError::UnboundEnergy);
        }
        Ok(Self {
            binding,
            id,
            observed_at,
            power,
            energy,
        })
    }

    /// The saved meter assignments this projection was captured against.
    #[must_use]
    pub fn binding(self) -> DryerInputBinding {
        self.binding
    }

    /// The immutable identity used to deduplicate redelivery.
    #[must_use]
    pub fn id(self) -> DryerInputId {
        self.id
    }

    /// Observation time of the power role, not the commit time or read time.
    #[must_use]
    pub fn observed_at(self) -> DateTime<Utc> {
        self.observed_at
    }

    /// Measured power or the captured unavailability boundary.
    #[must_use]
    pub fn power(self) -> PowerReading {
        self.power
    }

    /// Optional counter measured in this projection, never independently refreshed.
    #[must_use]
    pub fn energy(self) -> Option<EnergyKwh> {
        self.energy
    }
}
