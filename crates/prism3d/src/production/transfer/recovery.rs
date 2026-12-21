//! Trusted recovery only. Never treat printer idle, a timeout or a matching
//! filename as proof of either result. This is not a browser command.
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use crate::production::{Error, Outcome};

#[derive(Clone, Copy, Debug, PartialEq, Eq, sqlx::Type)]
#[sqlx(type_name = "production_start_result", rename_all = "snake_case")]
pub enum StartResult {
    Started,
    NotStarted,
}

/// Journal state, never an authorization to send. A claimed but interrupted
/// check needs a new review; an attempted job cannot be rearmed at all.
#[derive(Debug, PartialEq, Eq)]
pub enum StartState {
    Confirmed,
    Claimed,
    Expired,
    Uncertain { attempt: Uuid },
    Reconciled(StartResult),
}

#[derive(sqlx::FromRow)]
struct Entry {
    review_id: Uuid,
    claimed: bool,
    attempted: bool,
    expired: bool,
    result: Option<StartResult>,
}

/// Read after restart without requiring the original operator to be online.
/// No stored state can be converted back to a live StartAuthorization.
pub async fn start_state(pool: &PgPool, job: Uuid) -> Result<Option<StartState>, Error> {
    let row: Option<Entry> = sqlx::query_as(
        "select a.review_id,a.claimed_at is not null as claimed,
                a.attempted_at is not null as attempted,a.result,
                (clock_timestamp() >= a.expires_at or b.superseded_at is not null
                 or j.outcome is not null) as expired
         from production_start_authorizations a
         join production_bed_reviews b on b.id=a.review_id
         join production_jobs j on j.id=a.job_id
         where a.job_id=$1 order by attempted desc, a.confirmed_at desc limit 1",
    )
    .bind(job)
    .fetch_optional(pool)
    .await?;
    Ok(row.map(|entry| match entry.result {
        Some(result) => StartState::Reconciled(result),
        None if entry.attempted => StartState::Uncertain {
            attempt: entry.review_id,
        },
        None if entry.expired => StartState::Expired,
        None if entry.claimed => StartState::Claimed,
        None => StartState::Confirmed,
    }))
}

#[derive(sqlx::FromRow)]
pub(in crate::production) struct Attempt {
    result: Option<StartResult>,
}

/// Losing access or recording an ordinary outcome cannot reconcile an
/// unknown start. A known non-start produced no plate to inspect.
pub(in crate::production) async fn require_outcome(
    db: &mut PgConnection,
    job: Uuid,
    outcome: Outcome,
) -> Result<(), Error> {
    let Some(attempt) = attempted(db, job).await? else {
        return Ok(());
    };
    match (attempt.result, outcome) {
        (None, _) => Err(Error::StartAttempted),
        (Some(StartResult::NotStarted), Outcome::Accepted | Outcome::Rejected) => {
            Err(Error::Conflict)
        }
        _ => Ok(()),
    }
}

/// Only after locking the job. A NULL result on an existing attempt means
/// the printer is still reserved for reconciliation.
pub(in crate::production) async fn attempted(
    db: &mut PgConnection,
    job: Uuid,
) -> sqlx::Result<Option<Attempt>> {
    sqlx::query_as(
        "select result from production_start_authorizations where job_id=$1 and attempted_at is not null",
    )
    .bind(job)
    .fetch_optional(db)
    .await
}

/// For the trusted outcome reconciler after independent verification. This
/// records acceptance of a start, not completion or an accepted plate.
pub async fn reconcile_start(
    pool: &PgPool,
    job: Uuid,
    attempt: Uuid,
    result: StartResult,
) -> Result<(), Error> {
    let changed = sqlx::query(
        "update production_start_authorizations
         set result=$3,reconciled_at=coalesce(reconciled_at,clock_timestamp())
         where job_id=$1 and review_id=$2 and attempted_at is not null
           and (result is null or result=$3)",
    )
    .bind(job)
    .bind(attempt)
    .bind(result)
    .execute(pool)
    .await?;
    if changed.rows_affected() == 0 {
        return Err(Error::Conflict);
    }
    Ok(())
}
