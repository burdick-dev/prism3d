//! Validated measurement units shared by Machines v1 facts.

use std::num::NonZeroU32;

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

/// Slicer's finite, nonnegative quantity of filament in grams; not a ledger charge.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlannedGrams(f64);

/// A planned quantity is negative or non-finite.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("planned grams must be finite and nonnegative")]
pub struct InvalidPlannedGrams;

impl TryFrom<f64> for PlannedGrams {
    type Error = InvalidPlannedGrams;

    fn try_from(value: f64) -> Result<Self, Self::Error> {
        (value.is_finite() && value >= 0.0)
            .then_some(Self(value))
            .ok_or(InvalidPlannedGrams)
    }
}

impl From<PlannedGrams> for f64 {
    fn from(value: PlannedGrams) -> Self {
        value.0
    }
}

/// Positive set point reported by the equipment in degrees Celsius.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CelsiusSetPoint(NonZeroU32);

/// The set point is not positive.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("drying set point must be positive")]
pub struct InvalidCelsiusSetPoint;

impl TryFrom<u32> for CelsiusSetPoint {
    type Error = InvalidCelsiusSetPoint;

    fn try_from(value: u32) -> Result<Self, Self::Error> {
        NonZeroU32::new(value)
            .map(Self)
            .ok_or(InvalidCelsiusSetPoint)
    }
}

impl From<CelsiusSetPoint> for u32 {
    fn from(value: CelsiusSetPoint) -> Self {
        value.0.get()
    }
}
