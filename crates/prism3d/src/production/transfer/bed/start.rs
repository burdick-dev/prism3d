//! A separate, explicit start decision. No credential or replayable command
//! is persisted. Recovery can inspect the journal, not mint another handle.
use axum::http::HeaderMap;
use sqlx::{PgConnection, postgres::PgQueryResult};
use uuid::Uuid;

use super::{AppState, ArtifactStaging, BedReview, Error, Step};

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

    /// Claim once and repeat the read-only device checks. This operation
    /// stops at the durable pre-send marker; it does not issue a printer
    /// command. A successful return is NOT evidence that a print started.
    pub async fn consume_start(
        &self,
        state: &AppState,
        headers: &HeaderMap,
        authorization: &StartAuthorization,
    ) -> Result<(), Error> {
        let review = &authorization.0;
        let selection = review.answer(state, headers, Step::Consume).await?;
        self.verify(state, selection, review, Step::Consume).await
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
