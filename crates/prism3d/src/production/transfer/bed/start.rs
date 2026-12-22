//! A separate, explicit start decision. No credential or replayable command
//! is persisted. Recovery can inspect the journal, not mint another handle.
use axum::http::HeaderMap;
use sqlx::{PgConnection, PgPool, PgTransaction, postgres::PgQueryResult};
use uuid::Uuid;

use super::{AppState, ArtifactStaging, BedReview, Error, Reservation, Step, Transfer};

/// Opaque to callers. The database, not possession of this value, arbitrates
/// competing consumers. Keep it inside the trusted workflow.
pub struct StartAuthorization(BedReview);

impl ArtifactStaging {
    /// Call only for a distinct operator confirmation, never from clear_bed.
    pub async fn confirm_start(
        &self,
        state: &AppState,
        headers: &HeaderMap,
        review: &BedReview,
        printer: Uuid,
    ) -> Result<StartAuthorization, Error> {
        if printer != review.printer() {
            return Err(Error::ReviewRequired);
        }
        let selection = review.answer(state, headers, Step::Confirm).await?;
        self.verify(state, selection, review, Step::Confirm).await?;
        Ok(StartAuthorization(review.clone()))
    }

    /// Issue at most one physical start. Success means Moonraker acknowledged
    /// the request; it does not mean a print was observed or fulfilled.
    pub async fn start_print(
        &self,
        state: &AppState,
        headers: &HeaderMap,
        authorization: &StartAuthorization,
    ) -> Result<(), Error> {
        let review = &authorization.0;
        let selection = review.answer(state, headers, Step::Dispatch).await?;
        self.verify(state, selection, review, Step::Dispatch).await
    }
}

/// Constructed only by the session which committed the pre-send marker.
/// Neither lookup nor reconciliation can mint this capability.
pub(crate) struct Dispatch<'a>(pub(super) &'a Transfer);

impl Dispatch<'_> {
    pub(crate) async fn protect(&self, operation: &str) -> Result<(), Error> {
        let selection = &self.0.selection;
        let staging = selection
            .staging
            .as_ref()
            .ok_or(Error::OriginalUnavailable)?;
        let digest = staging.digest(&selection.artifact()?, operation).await?;
        if selection.input.original_sha256.as_deref() != Some(&digest) {
            return Err(Error::Invalid);
        }
        Ok(())
    }

    /// Reacquire after the marker commit and storage handoff. Keep the job,
    /// printer, credential, grants and attempt locked across the one POST.
    pub(crate) async fn guard(&self, pool: &PgPool) -> Result<PgTransaction<'static>, Error> {
        let review = &self.0.review.as_ref().ok_or(Error::ReviewRequired)?.bed;
        let mut tx = pool.begin().await?;
        let current = Reservation::lock_current(&mut tx, review.job, &review.caller).await?;
        // Acquire the attempt lock before sampling the clock. This later
        // bound excludes jobs which began during the storage handoff.
        let ready = sqlx::query(
            "with locked as (
                select a.review_id from production_start_authorizations a
                join production_bed_reviews b on b.id=a.review_id
                where a.review_id=$1 and a.job_id=$2 and a.result is null
                  and a.attempted_at is not null and b.superseded_at is null
                for update of a,b
             ), stamp as (select review_id,clock_timestamp() as t from locked)
             update production_start_authorizations a set sending_at=stamp.t
             from stamp where a.review_id=stamp.review_id and a.sending_at is null
               and stamp.t >= a.attempted_at and stamp.t < a.expires_at",
        )
        .bind(review.id)
        .bind(review.job)
        .execute(&mut *tx)
        .await?;
        review.check(&current)?;
        if ready.rows_affected() != 1 || review.caller.expired() {
            return Err(Error::ReviewRequired);
        }
        Ok(tx)
    }

    pub(crate) async fn accepted(
        &self,
        mut guard: PgTransaction<'_>,
        expected: &str,
    ) -> Result<(), Error> {
        let review = &self.0.review.as_ref().ok_or(Error::ReviewRequired)?.bed;
        // No allocation is longer than `isize::MAX` bytes, so the length always converts.
        let size = i64::try_from(self.0.bytes.len()).unwrap_or(i64::MAX);
        let result = sqlx::query(
            "update production_start_authorizations
             set result='started',reconciled_at=clock_timestamp(),acknowledged_at=clock_timestamp(),
                 expected_printer_job=$2,original_size=$3
             where review_id=$1 and attempted_at is not null and result is null",
        )
        .bind(review.id)
        .bind(expected)
        .bind(size)
        .execute(&mut *guard)
        .await?;
        if result.rows_affected() != 1 {
            return Err(Error::StartUncertain);
        }
        guard.commit().await?;
        Ok(())
    }
}

type Change = Result<PgQueryResult, sqlx::Error>;

// The job lock serializes all transitions with new bed reviews and outcomes.
// Never let a network failure turn a stale decision into a retryable one.
pub(super) async fn request(db: &mut PgConnection, review: Uuid) -> Change {
    sqlx::query(
        "update production_bed_reviews set start_requested_at=clock_timestamp()
         where id=$1 and cleared_at is not null and start_requested_at is null
           and superseded_at is null and cleared_at <= clock_timestamp()
           and reviewed_at > clock_timestamp() - interval '2 minutes'",
    )
    .bind(review)
    .execute(db)
    .await
}

pub(super) async fn authorize(db: &mut PgConnection, review: Uuid) -> Change {
    // Cap the lifetime from the operator's action, not from the end of I/O.
    sqlx::query(
        "with decision as (
             select id,job_id,start_requested_at,clock_timestamp() as checked,
                    least(start_requested_at + interval '30 seconds',
                          reviewed_at + interval '2 minutes') as expires
             from production_bed_reviews
             where id=$1 and cleared_at is not null and superseded_at is null
         )
         insert into production_start_authorizations(review_id,job_id,confirmed_at,expires_at)
         select id,job_id,checked,expires from decision
         where start_requested_at <= checked and checked < expires
         on conflict (review_id) do nothing",
    )
    .bind(review)
    .execute(db)
    .await
}

pub(super) async fn claim(db: &mut PgConnection, review: Uuid) -> Change {
    sqlx::query(
        "with stamp as (select clock_timestamp() as t)
         update production_start_authorizations a set claimed_at=stamp.t
         from production_bed_reviews b, stamp
         where a.review_id=$1 and b.id=a.review_id and b.superseded_at is null
           and a.claimed_at is null and stamp.t >= a.confirmed_at and stamp.t < a.expires_at",
    )
    .bind(review)
    .execute(db)
    .await
}

pub(super) async fn consume(db: &mut PgConnection, review: Uuid) -> Change {
    // Committing this marker is the point of no automatic retry. If the
    // process disappears afterwards, even before sending, assume uncertainty.
    sqlx::query(
        "with stamp as (select clock_timestamp() as t)
         update production_start_authorizations a set attempted_at=stamp.t
         from production_bed_reviews b, stamp
         where a.review_id=$1 and b.id=a.review_id and b.superseded_at is null
           and a.attempted_at is null and stamp.t >= a.claimed_at and stamp.t < a.expires_at",
    )
    .bind(review)
    .execute(db)
    .await
}
