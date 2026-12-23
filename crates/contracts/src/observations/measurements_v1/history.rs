use std::{
    future::Future,
    num::{NonZeroU32, NonZeroU64},
    pin::Pin,
};

use chrono::{DateTime, Utc};

use super::{Finite, HistoryGrant, Observation};

/// A nonempty, half-open UTC interval.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TimeRange {
    start: DateTime<Utc>,
    end: DateTime<Utc>,
}

impl TimeRange {
    /// Construct a range only if the end is strictly after the start.
    #[must_use]
    pub fn new(start: DateTime<Utc>, end: DateTime<Utc>) -> Option<Self> {
        (start < end).then_some(Self { start, end })
    }

    /// Inclusive start of the range.
    #[must_use]
    pub fn start(self) -> DateTime<Utc> {
        self.start
    }

    /// Exclusive end of the range.
    #[must_use]
    pub fn end(self) -> DateTime<Utc> {
        self.end
    }
}

/// The latest retained observation in scope, with a time reference for age.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Latest {
    /// Read time for age calculations; does not make a cached sample fresh.
    pub as_of: DateTime<Utc>,
    /// No retained observation within this binding, not a zero or an outage.
    pub observation: Option<Observation>,
}

/// Evidence for display, never an input to detector recovery.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum HistoryPoint {
    Sample(Observation),
    /// Exact support of a display aggregate. Never spans a gap or the edge of
    /// the requested interval or grant, even if a stored bucket does.
    Mean {
        over: TimeRange,
        value: Finite,
        last_target: Option<Finite>,
    },
}

/// Why a part of the requested range does not have graph coverage.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GapReason {
    Outage,
    NotCaptured,
    Expired,
    Unknown,
}

/// Uncovered span wholly within the requested interval.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CoverageGap {
    pub over: TimeRange,
    pub reason: GapReason,
}

/// Nonempty statistics from valid covered samples.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Summary {
    pub count: NonZeroU64,
    pub mean: Finite,
    pub min: Finite,
    pub max: Finite,
}

/// One bounded history response for one authorized range.
#[derive(Debug, Clone, PartialEq)]
pub struct HistorySlice {
    pub points: Vec<HistoryPoint>,
    pub gaps: Vec<CoverageGap>,
    /// From all valid covered samples before reducing points for display.
    /// No valid covered samples means `None`.
    pub summary: Option<Summary>,
}

/// Failures distinct from a successful read without observations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ReadError {
    #[error("the caller has no access to this binding and operation")]
    Forbidden,
    #[error("the optional integration is not installed")]
    Absent,
    #[error("the installed integration cannot serve the read")]
    Unavailable,
    #[error("the requested point budget cannot represent the range faithfully")]
    PointBudget,
}

/// Latest and graph history reads, separate from unreduced recovery.
pub trait HistoryReader: Send + Sync {
    /// Get the newest retained evidence in the authorized interval.
    ///
    /// # Errors
    /// Returns `Forbidden`, `Absent` or `Unavailable` for a failed read.
    fn latest<'a>(
        &'a self,
        grant: &'a HistoryGrant,
    ) -> Pin<Box<dyn Future<Output = Result<Latest, ReadError>> + Send + 'a>>;

    /// Refuse a range outside the grant; do not clip and answer as if the whole
    /// request was authorized. The budget bounds points plus gaps in the answer.
    ///
    /// # Errors
    /// Returns `PointBudget` if faithful evidence cannot fit, or a typed read
    /// error if the authorized range cannot be served.
    fn range<'a>(
        &'a self,
        grant: &'a HistoryGrant,
        range: TimeRange,
        point_budget: NonZeroU32,
    ) -> Pin<Box<dyn Future<Output = Result<HistorySlice, ReadError>> + Send + 'a>>;
}
