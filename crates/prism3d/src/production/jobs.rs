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
pub(super) struct Demand {
    submitter: Uuid,
    grant_version: i64,
    copies: i32,
    pub(super) assigned_printer: Option<Uuid>,
}

impl Demand {
    /// Both the acting profile and the original submitter need printer access.
    pub(super) async fn authorize(
        &self,
        db: &mut PgConnection,
        caller: &AuthenticatedSession,
        printer: Uuid,
    ) -> Result<(), Error> {
        let assignment = Action::Assign { printer };
        let manage = Action::ManageRequest {
            submitter: self.submitter,
        };
        let owner = permissions::access(db, self.submitter, self.grant_version).await?;
        let actor = permissions::hold_grant(db, caller, manage).await?;
        if !actor.is_some_and(|access| access.allows(assignment))
            || !owner.is_some_and(|access| access.allows(assignment))
        {
            return Err(Error::Forbidden);
        }
        Ok(())
    }
}

async fn lock_demand(db: &mut PgConnection, request: Uuid) -> Result<Demand, Error> {
    // Serialize capacity decisions per request. Under READ COMMITTED the
    // following counts see reservations committed while we waited.
    sqlx::query_as::<_, Demand>(
        "select s.submitter,s.grant_version,r.copies,r.assigned_printer
         from production_requests r join production_submissions s on s.id=r.submission_id
         where r.id=$1 for update of r",
    )
    .bind(request)
    .fetch_optional(db)
    .await?
    .ok_or(Error::Missing)
}

/// Account for one job after the workflow has checked eligibility, rights
/// and its independent hold. Returns true only for a new reservation. There
/// is deliberately no transition from a reservation to a printer command.
pub async fn claim(state: &AppState, headers: &HeaderMap, job: Claim) -> Result<bool, Error> {
    let assignment = Action::Assign {
        printer: job.printer_id,
    };
    let (mut tx, caller) = begin(state, headers, assignment).await?;
    let created = reserve(&mut tx, &caller, job, None).await?;
    tx.commit().await?;
    Ok(created)
}

pub(super) async fn reserve(
    db: &mut PgConnection,
    caller: &AuthenticatedSession,
    job: Claim,
    expected_model: Option<&str>,
) -> Result<bool, Error> {
    let demand = lock_demand(db, job.request_id).await?;
    demand.authorize(db, caller, job.printer_id).await?;
    if job.replayed(db).await? {
        return Ok(false);
    }
    if job.id == job.request_id
        || demand
            .assigned_printer
            .is_some_and(|id| id != job.printer_id)
        || !job.has_capacity(db, demand.copies).await?
    {
        return Err(Error::Conflict);
    }
    let binding = printers::lock_idle(db, job.printer_id)
        .await?
        .ok_or(Error::Conflict)?;
    if expected_model.is_some() && binding.model.as_deref() != expected_model {
        return Err(Error::Unsupported);
    }
    // Different requests can race for the same printer. The partial unique
    // index arbitrates that race, including across processes.
    let saved = sqlx::query(
        "insert into production_jobs (id,request_id,printer_id,replaces,printer_revision,printer_model)
         values ($1,$2,$3,$4,$5,$6) on conflict do nothing",
    )
    .bind(job.id)
    .bind(job.request_id)
    .bind(job.printer_id)
    .bind(job.replaces)
    .bind(binding.revision)
    .bind(binding.model)
    .execute(db)
    .await?;
    if saved.rows_affected() == 0 {
        return Err(Error::Conflict);
    }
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
    // An uncertain start must keep the printer reserved, even across
    // restarts or a revoked grant. An ordinary outcome is not reconciliation.
    if let Some(attempt) = super::transfer::recovery::attempted(&mut tx, job).await? {
        match attempt.result {
            None => return Err(Error::StartAttempted),
            Some(super::StartResult::NotStarted)
                if matches!(outcome, Outcome::Accepted | Outcome::Rejected) =>
            {
                return Err(Error::Conflict);
            }
            _ => {}
        }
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
