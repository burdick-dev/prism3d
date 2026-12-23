//! Usage observes printer reports and commits full revisions. It neither
//! identifies inventory spools nor has a path back to equipment.

mod evidence;
mod store;

use std::collections::HashMap;

use chrono::{DateTime, Utc};
use sqlx::{PgPool, PgTransaction};
use uuid::Uuid;

use self::evidence::{Outcome, State};
use super::status::PrinterStatus;
pub use store::UsageFeed;

/// The retained material observation controlling each slot at the accepted poll.
/// Missing or ambiguous evidence never receives a timestamp.
pub(super) type OccupancyStamps = HashMap<(String, Option<String>, i32), DateTime<Utc>>;

#[derive(Clone, Copy)]
pub(super) struct Subject {
    pub machine: Uuid,
    pub job: Uuid,
}

#[derive(Clone, Copy)]
pub(super) struct Sample<'a> {
    pub update: &'a PrinterStatus,
    pub occupancy: &'a OccupancyStamps,
}

/// Keeps observed evidence through a failed write while this session lives.
/// The durable copy is authoritative after a restart or lost commit reply.
#[derive(Default)]
pub(super) struct Usage {
    pending: Option<(Uuid, State)>,
}

impl Usage {
    pub(super) async fn start(
        tx: &mut PgTransaction<'_>,
        subject: Subject,
        sample: Sample<'_>,
    ) -> sqlx::Result<()> {
        let before = State::default();
        let mut next = State::default();
        next.observe(sample.update, Some(sample.occupancy));
        store::save(tx, subject, &before, next).await
    }

    pub(super) async fn observe(
        &mut self,
        pool: &PgPool,
        subject: Subject,
        update: &PrinterStatus,
    ) -> sqlx::Result<()> {
        if update.state == "unavailable" {
            return Ok(());
        }
        let mut tx = pool.begin().await?;
        self.record(&mut tx, subject, Some(update), None).await?;
        tx.commit().await?;
        self.committed();
        Ok(())
    }

    pub(super) async fn finish(
        &mut self,
        tx: &mut PgTransaction<'_>,
        subject: Subject,
        update: Option<&PrinterStatus>,
        finished: bool,
    ) -> sqlx::Result<()> {
        let outcome = if finished {
            Outcome::Finished
        } else {
            Outcome::EndedWithoutSuccess
        };
        self.record(tx, subject, update, Some(outcome)).await
    }

    async fn record(
        &mut self,
        tx: &mut PgTransaction<'_>,
        subject: Subject,
        update: Option<&PrinterStatus>,
        outcome: Option<Outcome>,
    ) -> sqlx::Result<()> {
        let before = store::load(tx, subject.job).await?;
        let mut next = match &self.pending {
            Some((id, pending)) if *id == subject.job => pending.clone(),
            _ => before.clone(),
        };
        if let Some(update) = update {
            next.observe(update, None);
        }
        if let Some(outcome) = outcome {
            next.outcome = outcome;
        }
        self.pending = Some((subject.job, next.clone()));
        store::save(tx, subject, &before, next).await
    }

    pub(super) fn committed(&mut self) {
        self.pending = None;
    }
}

#[cfg(test)]
#[path = "usage_tests.rs"]
mod tests;
