//! Only a separate operator confirmation creates a start instruction.
//! The trusted workflow owns writes; shared queue views remain read-only.
mod jobs;
#[cfg(unix)]
mod projects;
mod queue;
mod submit;
mod transfer;
pub mod u1;

use axum::http::HeaderMap;
use sqlx::PgTransaction;

use crate::app::AppState;
use crate::permissions::{self, Action};
use crate::sign_in::{AuthenticatedSession, current_session};

pub use jobs::{Claim, Outcome, claim, decide};
#[cfg(unix)]
pub use projects::{ArtifactStaging, DesktopPlate};
pub(crate) use queue::routes;
pub use submit::{Format, Plate, Requirements, Source, submit};
#[cfg(unix)]
pub(crate) use transfer::bed::start::Dispatch;
#[cfg(unix)]
pub use transfer::bed::start::StartAuthorization;
#[cfg(unix)]
pub use transfer::bed::{BedCheck, BedReview};
pub use transfer::recovery::{StartResult, StartState, reconcile_start, start_state};
pub(crate) use transfer::{Receipt, Transfer};
pub use transfer::{Staged, stage_gcode};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("a current workshop session is required")]
    Unauthorized,
    #[error("this profile cannot manage the requested work")]
    Forbidden,
    #[error("invalid plate selection or outcome")]
    Invalid,
    #[error("Snapmaker U1 preflight: {0}")]
    Preflight(#[from] u1::Blocker),
    #[error("the production request or job was not found")]
    Missing,
    #[error("the decision conflicts with existing work")]
    Conflict,
    #[error("inspect the installed plate and confirm that the bed is clear")]
    BedNotClear,
    #[error("review the exact verified transfer and inspect the bed again")]
    ReviewRequired,
    #[error(
        "this job already crossed the start boundary; reconcile it before recording an outcome"
    )]
    StartAttempted,
    #[error("the start was not confirmed; reconcile the attempt without resending it")]
    StartUncertain,
    #[error("this machine or file does not support staging")]
    Unsupported,
    #[error("the printer is not available for transfer")]
    Unavailable,
    #[error("the protected Projects original is unavailable")]
    OriginalUnavailable,
    #[error("the file on the printer could not be verified")]
    Unverified,
    #[error("the previous transfer has no confirmed receipt; reconcile the job")]
    ReconciliationRequired,
    #[error("the printer reported an unexpected start or enqueue; reconcile the job")]
    UnexpectedPrint,
    #[error("production storage failed")]
    Database(#[from] sqlx::Error),
}

async fn begin(
    state: &AppState,
    headers: &HeaderMap,
    action: Action,
) -> Result<(PgTransaction<'static>, AuthenticatedSession), Error> {
    let caller = current_session(state, headers)
        .await
        .ok_or(Error::Unauthorized)?;
    let mut tx = state
        .pool
        .begin_with("begin isolation level read committed")
        .await?;
    if !permissions::hold(&mut tx, &caller, action).await? {
        return Err(Error::Forbidden);
    }
    Ok((tx, caller))
}
