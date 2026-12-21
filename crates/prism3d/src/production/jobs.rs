use axum::http::HeaderMap;
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use super::{Action, AppState, AuthenticatedSession, Error, begin};
use crate::{permissions, printers};

#[derive(Clone, Copy, Debug, PartialEq, Eq, sqlx::FromRow)]
pub struct Claim {
    /// The job's independent reference, never the pending request's hold.
    pub id: Uuid,
    pub request_id: Uuid,
    pub printer_id: Uuid,
    pub replaces: Option<Uuid>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, sqlx::Type)]
#[sqlx(type_name = "production_outcome", rename_all = "lowercase")]
pub enum Outcome {
    Accepted,
    Failed,
    Cancelled,
    Rejected,
}

#[derive(sqlx::FromRow)]
struct Demand {
    submitter: Uuid,
    grant_version: i64,
    copies: i32,
    assigned_printer: Option<Uuid>,
}

/// Coordinating another person's work requires both the actor's authority
/// over that request and the original submitter's current printer grant.
async fn lock_demand(
    db: &mut PgConnection,
    caller: &AuthenticatedSession,
    request: Uuid,
    assignment: Action,
) -> Result<Demand, Error> {
    // Serialize capacity decisions per request. Under READ COMMITTED the
    // following counts see reservations committed while we waited.
    let demand = sqlx::query_as::<_, Demand>(
        "select s.submitter,s.grant_version,r.copies,r.assigned_printer
         from production_requests r join production_submissions s on s.id=r.submission_id
         where r.id=$1 for update of r",
    )
    .bind(request)
    .fetch_optional(&mut *db)
    .await?
    .ok_or(Error::Missing)?;
    let manage = Action::ManageRequest {
        submitter: demand.submitter,
    };
    if !permissions::hold(db, caller, manage).await?
        || !permissions::access(db, demand.submitter, demand.grant_version)
            .await?
            .is_some_and(|owner| owner.allows(assignment))
    {
        return Err(Error::Forbidden);
    }
    Ok(demand)
}

/// Account for one job after the workflow has checked eligibility, rights
/// and its independent hold. Returns true only for a new reservation. There
/// is deliberately no transition from a reservation to a printer command.
pub async fn claim(state: &AppState, headers: &HeaderMap, job: Claim) -> Result<bool, Error> {
    let assignment = Action::Assign {
        printer: job.printer_id,
    };
    let (mut tx, caller) = begin(state, headers, assignment).await?;
    let demand = lock_demand(&mut tx, &caller, job.request_id, assignment).await?;
    if job.replayed(&mut tx).await? {
        return Ok(false);
    }
    if job.id == job.request_id
        || demand
            .assigned_printer
            .is_some_and(|id| id != job.printer_id)
        || !job.has_capacity(&mut tx, demand.copies).await?
        || !printers::lock_idle(&mut tx, job.printer_id).await?
    {
        return Err(Error::Conflict);
    }
    // Different requests can race for the same printer. The partial unique
    // index arbitrates that race, including across processes.
    let saved = sqlx::query(
        "insert into production_jobs (id,request_id,printer_id,replaces)
         values ($1,$2,$3,$4) on conflict do nothing",
    )
    .bind(job.id)
    .bind(job.request_id)
    .bind(job.printer_id)
    .bind(job.replaces)
    .execute(&mut *tx)
    .await?;
    if saved.rows_affected() == 0 {
        return Err(Error::Conflict);
    }
    tx.commit().await?;
    Ok(true)
}

impl Claim {
    /// A lost receipt must still be recognizable after the printer becomes
    /// busy or the job ends. Never reuse an ID for a different decision.
    async fn replayed(self, db: &mut PgConnection) -> Result<bool, Error> {
        let existing = sqlx::query_as::<_, Self>(
            "select id,request_id,printer_id,replaces from production_jobs where id=$1",
        )
        .bind(self.id)
        .fetch_optional(db)
        .await?;
        match existing {
            None => Ok(false),
            Some(saved) if saved == self => Ok(true),
            Some(_) => Err(Error::Conflict),
        }
    }

    async fn has_capacity(self, db: &mut PgConnection, copies: i32) -> sqlx::Result<bool> {
        if let Some(previous) = self.replaces {
            return sqlx::query_scalar(
                "select exists(select from production_jobs where request_id=$1 and id=$2
                 and outcome in ('failed','cancelled','rejected'))",
            )
            .bind(self.request_id)
            .bind(previous)
            .fetch_one(db)
            .await;
        }
        // Each original job consumes one slot even on failure. Only a named
        // replacement can reuse that slot, and each predecessor has one child.
        sqlx::query_scalar(
            "select count(*) < $2 from production_jobs where request_id=$1 and replaces is null",
        )
        .bind(self.request_id)
        .bind(i64::from(copies))
        .fetch_one(db)
        .await
    }
}

/// Reconcile a known production job, including after the submitter lost
/// access. Never infer this decision from an observed filename or print end.
pub async fn decide(
    pool: &PgPool,
    job: Uuid,
    outcome: Outcome,
    reason: Option<&str>,
) -> Result<(), Error> {
    let reason = reason.map(str::trim);
    if (outcome == Outcome::Rejected) != reason.is_some() || reason == Some("") {
        return Err(Error::Invalid);
    }
    let mut tx = pool.begin().await?;
    let (prior, explanation): (Option<Outcome>, Option<String>) = sqlx::query_as(
        "select outcome,rejection_reason from production_jobs where id=$1 for update",
    )
    .bind(job)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(Error::Missing)?;
    if prior == Some(outcome) && explanation.as_deref() == reason {
        return Ok(());
    }
    if prior.is_some() && !(prior == Some(Outcome::Accepted) && outcome == Outcome::Rejected) {
        return Err(Error::Conflict);
    }
    sqlx::query(
        "update production_jobs set outcome=$2,rejection_reason=$3,decided_at=clock_timestamp()
         where id=$1",
    )
    .bind(job)
    .bind(outcome)
    .bind(reason)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(())
}
