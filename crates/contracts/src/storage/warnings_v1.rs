//! Read-only Storage warning decisions for the installation's notification worker.

use super::objects_v1::{LocationId, Operation};

/// Version of the warning source, independent of object access.
pub const VERSION: u16 = 1;

/// A low-space rule, not a write limit or a placement trigger.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Threshold {
    #[default]
    Off,
    /// Inclusive remaining admission budget in bytes.
    RemainingBytes(u64),
    /// Inclusive whole percentage of the effective destination limit.
    RemainingPercent(u8),
}

/// A point-in-time observation. Only `Low` means the threshold was reached.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WarningState {
    Disabled,
    AboveThreshold,
    Low,
    /// A previously configured percentage no longer has a positive denominator.
    NoLimit,
    /// The destination could not be verified. This is not a space measurement.
    Unavailable,
}

/// The rule used for this observation, without any owner or connection data.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WarningSample {
    pub threshold: Threshold,
    pub state: WarningState,
}

/// A release-wired capability, never a user-facing API. Errors do not establish
/// recovery. A consumer can sample independent destinations separately.
pub trait WarningSource: Send + Sync {
    /// Enumerate enrolled locations, excluding unfinished registrations.
    fn destinations(&self) -> Operation<'_, Vec<LocationId>>;

    /// Check the current rule and destination without reserving or moving data.
    fn sample(&self, id: LocationId) -> Operation<'_, WarningSample>;
}
