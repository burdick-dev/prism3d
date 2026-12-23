//! Filament drying evidence and recorded results, not a dryer command surface.

use std::{future::Future, num::NonZeroU64, pin::Pin};

use chrono::{DateTime, Utc};

use super::stock_v1::{PlaceId, SpoolId};
use crate::{
    host::identity_v1::{Caller, IdentityError},
    ids::uuid_id,
    machines::materials_v1::{
        AmsDryingInterval, CelsiusSetPoint, DryingIntervalId, DryingRunId, DryingState, FeedId,
    },
    observations::measurements_v1::Finite,
};

/// Version of the in-process Filament drying result interface.
pub const VERSION: u16 = 1;

uuid_id!(
    /// Filament history entry, not a Machines interval ID or a meter sample.
    EntryId
);
uuid_id!(
    /// Equality token refreshed when a Filament result changes.
    EntryRevision
);
uuid_id!(
    /// Filament session shared by separately recorded spool visits.
    SessionId
);

/// An observed end is different from an interruption and from ongoing evidence.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParticipationEnd {
    Ongoing,
    CompletedAt(DateTime<Utc>),
    InterruptedAfter(DateTime<Utc>),
}

/// The time covered for a particular recorded entry, not its plan duration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Participation {
    pub started_at: DateTime<Utc>,
    pub end: ParticipationEnd,
}

impl Participation {
    /// Map AMS interval evidence without guessing an end or a spool on reconnect.
    ///
    /// # Errors
    /// Returns `ReversedInterval` when a supplied end or last observation
    /// precedes the start.
    pub fn from_ams(interval: &AmsDryingInterval) -> Result<Self, DryingEvidenceError> {
        let end = match interval.state {
            DryingState::Open => ParticipationEnd::Ongoing,
            DryingState::EndedAt(at) if at >= interval.present_from => {
                ParticipationEnd::CompletedAt(at)
            }
            DryingState::UncertainAfter(at) if at >= interval.present_from => {
                ParticipationEnd::InterruptedAfter(at)
            }
            DryingState::EndedAt(_) | DryingState::UncertainAfter(_) => {
                return Err(DryingEvidenceError::ReversedInterval);
            }
        };
        Ok(Self {
            started_at: interval.present_from,
            end,
        })
    }
}

/// Evidence that cannot be used to advance a dryer projection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum DryingEvidenceError {
    #[error("the end evidence is older than the start")]
    ReversedInterval,
}

/// Provenance of the result, not permission to access the source history.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DryingSource {
    Manual,
    Ams {
        source: FeedId,
        run: DryingRunId,
        interval: DryingIntervalId,
        revision: NonZeroU64,
    },
    Automatic(SessionId),
    Assisted(SessionId),
}

/// The target and any measured values are independent and may be absent.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Conditions {
    pub target_celsius: Option<CelsiusSetPoint>,
    pub target_seconds: Option<NonZeroU64>,
    pub manual_celsius: Option<CelsiusSetPoint>,
    pub measured_peak_celsius: Option<Finite>,
    pub measured_peak_watts: Option<Finite>,
    pub measured_energy_kwh: Option<Finite>,
}

/// Exact resource for which the caller can see the result.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DryingSubject {
    Spool(SpoolId),
    Place(PlaceId),
}

/// A place review may exist before the session credits any spool.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DryingResultId {
    Entry(EntryId),
    SessionReview(SessionId),
}

/// Why an owner result has not been settled into confirmed spool history.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReviewReason {
    Unassigned,
    Interrupted,
}

/// One current Filament result for the requested subject; other participants
/// and raw meter evidence are not returned by this port.
#[derive(Debug, Clone, PartialEq)]
pub struct DryingResult {
    pub id: DryingResultId,
    pub revision: EntryRevision,
    pub source: DryingSource,
    pub place: Option<PlaceId>,
    pub participation: Participation,
    pub conditions: Conditions,
    pub review: Option<ReviewReason>,
}

/// A read can fail without establishing that a result or participant is absent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum DryingReadError {
    #[error(transparent)]
    Identity(#[from] IdentityError),
    #[error("Filament cannot establish the drying result")]
    Unavailable,
}

/// Scoped drying result lookup. Detection, manual entry and review writes stay
/// with Filament, as do the private screen and public HTTP v1 payloads.
pub trait DryingReader: Send + Sync {
    /// Verify current inventory admission and access to `subject` first.
    /// A session review is place-scoped, never a spool's credited history.
    /// `Ok(None)` means the result does not exist for that subject, not that the
    /// owner failed or that an observation gap proves the spool was not dried.
    ///
    /// # Errors
    /// Rejects unauthorized or unavailable reads.
    fn result<'a>(
        &'a self,
        caller: &'a Caller,
        subject: DryingSubject,
        id: DryingResultId,
    ) -> Pin<Box<dyn Future<Output = Result<Option<DryingResult>, DryingReadError>> + Send + 'a>>;
}
