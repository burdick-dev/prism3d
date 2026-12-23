//! A release selects the finite recovery window for each registered durable
//! reader. This policy does not change any published feed cursor or page shape.

use std::num::NonZeroU64;

use chrono::{DateTime, TimeDelta, Utc};

/// Version of the retention check, independent of the record or cursor version.
pub const VERSION: u16 = 1;

/// Minimum commit age and minimum number of positions protected from pruning.
/// Both are mandatory, explicit choices for each installed feed, not a promise
/// of indefinite backlog or a single age based on printer event timestamps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecoveryWindow {
    minimum_age: TimeDelta,
    minimum_positions: NonZeroU64,
}

/// Pruning results in addition to the owner's separately verified protections.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Retention {
    Keep,
    Eligible,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum RetentionError {
    #[error("no positive minimum commit age")]
    InvalidPolicy,
    #[error("commit order or time is unverifiable")]
    InvalidEvidence,
}

impl RecoveryWindow {
    /// Set the minimum age and position count agreed at registration.
    ///
    /// # Errors
    /// Refuses a zero or negative age.
    pub fn new(
        minimum_age: TimeDelta,
        minimum_positions: NonZeroU64,
    ) -> Result<Self, RetentionError> {
        if minimum_age <= TimeDelta::zero() {
            return Err(RetentionError::InvalidPolicy);
        }
        Ok(Self {
            minimum_age,
            minimum_positions,
        })
    }

    /// Check one position using the owner's verified commit time, not event
    /// time. The caller considers a contiguous prefix and advances its floor
    /// atomically with pruning under the same committed tail and timeline.
    /// Evidence/holds needed for exact reconciliation may outlive this check.
    ///
    /// # Errors
    /// Refuses a position ahead of the committed tail or time in the future.
    pub fn retention(
        self,
        position: NonZeroU64,
        committed: DateTime<Utc>,
        tail: u64,
        now: DateTime<Utc>,
    ) -> Result<Retention, RetentionError> {
        let age = now.signed_duration_since(committed);
        let newer = tail
            .checked_sub(position.get())
            .filter(|_| age >= TimeDelta::zero())
            .ok_or(RetentionError::InvalidEvidence)?;
        if newer >= self.minimum_positions.get() && age >= self.minimum_age {
            Ok(Retention::Eligible)
        } else {
            Ok(Retention::Keep)
        }
    }
}
