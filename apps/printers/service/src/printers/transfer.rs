//! Trusted, in-process port for the session's queued file worker. The caller
//! owns workflow authority and durability; the session owns device I/O.
use std::future::Future;

use bytes::Bytes;
use uuid::Uuid;

use super::u1;

pub const MAX_GCODE: usize = 64 * 1024 * 1024;

/// The exact original, tied to the connection and reviewed slice facts.
pub struct Request {
    pub bytes: Bytes,
    pub checksum: String,
    pub revision: Option<Uuid>,
    pub model: Option<String>,
    pub reviewed: u1::Reviewed,
}

impl Request {
    /// The session can be replaced while a transfer is waiting in the queue.
    /// Both the binding revision and model must still match before probing.
    pub(super) fn matches_binding(&self, revision: Uuid, model: &str) -> bool {
        self.revision == Some(revision) && self.model.as_deref() == Some(model)
    }
}

/// Evidence about bytes only. Neither result is a dispatch authorization.
#[derive(Debug, PartialEq, Eq)]
pub enum Staged {
    Uploaded,
    /// A previously verified transfer still matches. No new upload was sent.
    Present,
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("invalid file transfer")]
    Invalid,
    #[error("Snapmaker U1 preflight: {0}")]
    Preflight(#[from] u1::Blocker),
    #[error("the printer is no longer ready for the requested transfer")]
    Conflict,
    #[error("the start was not confirmed")]
    StartUncertain,
    #[error("this machine or file does not support staging")]
    Unsupported,
    #[error("the printer is not available for transfer")]
    Unavailable,
    #[error("the file on the printer could not be verified")]
    Unverified,
    #[error("the printer reported an unexpected start or enqueue")]
    UnexpectedPrint,
}

pub struct Reservation<G> {
    pub destination: Uuid,
    pub guard: G,
    /// Only a newly committed destination permits an upload, and only when
    /// this is not a read-only review.
    pub fresh: bool,
}

pub enum Receipt {
    Verified,
    UnexpectedPrint,
}

#[cfg(unix)]
pub enum Verification {
    /// Bed clearance must end in a fresh readiness probe.
    ReadinessLast(Uuid),
    /// Start decisions must end in an exact readback.
    ReadbackLast(Uuid),
}

/// Held by a single queued command; do not acquire guards before enqueueing.
/// Dropping a guard without its receipt must not make a write replayable.
pub trait Continuation: Send + Sync + 'static {
    type Error: From<Error> + Send + 'static;
    type Guard: Send;
    #[cfg(unix)]
    type Attempt<'a>: StartAttempt<Error = Self::Error>
    where
        Self: 'a;

    #[cfg(unix)]
    fn verified_destination(
        &self,
    ) -> impl Future<Output = Result<Option<Verification>, Self::Error>> + Send;

    /// Recheck authority after the probe. For a fresh destination, commit its
    /// reservation before returning the guard that spans the upload.
    fn reserve(&self)
    -> impl Future<Output = Result<Reservation<Self::Guard>, Self::Error>> + Send;

    fn record_receipt(
        &self,
        guard: Self::Guard,
        receipt: Receipt,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;

    /// Commit the read-only review. Return a start continuation only after
    /// committing the single-use attempt marker.
    #[cfg(unix)]
    fn record_verification(
        &self,
        guard: Self::Guard,
    ) -> impl Future<Output = Result<Option<Self::Attempt<'_>>, Self::Error>> + Send;
}

#[cfg(unix)]
pub enum Protection {
    Activate,
    Uncertain,
}

/// The post-marker side of a one-shot start. It performs no printer I/O.
#[cfg(unix)]
pub trait StartAttempt: Send + Sync {
    type Error;
    type Guard: Send;

    fn protect(
        &self,
        protection: Protection,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;

    /// Reacquire authority after the storage handoff and final device checks.
    fn guard(&self) -> impl Future<Output = Result<Self::Guard, Self::Error>> + Send;

    fn accepted(
        &self,
        guard: Self::Guard,
        expected_job: &str,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reviewed_bytes_cannot_cross_a_replaced_binding_or_model() {
        let revision = Uuid::from_u128(1);
        let request = Request {
            bytes: Bytes::new(),
            checksum: String::new(),
            revision: Some(revision),
            model: Some("snapmaker-u1".into()),
            reviewed: u1::Reviewed {
                nozzle_microns: None,
                materials: vec![],
            },
        };
        assert!(request.matches_binding(revision, "snapmaker-u1"));
        assert!(!request.matches_binding(Uuid::from_u128(2), "snapmaker-u1"));
        assert!(!request.matches_binding(revision, "another-model"));
    }
}
