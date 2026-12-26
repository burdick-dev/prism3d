use std::time::SystemTime;

use prism3d_contracts::storage::objects_v1::StorageError;
use prism3d_storage::registry::TierPreview;
use tokio::time::timeout;
use uuid::Uuid;

use super::super::{MAX_MANAGED_MOVE, Move, STORAGE_TIMEOUT, records};
use super::{
    Approval, ProjectTierOutcome as Outcome, ProjectTierStep as Step, ProjectTiering, database,
    journal, metadata, refusal,
};
use crate::library::working;

impl ProjectTiering {
    /// Trusted worker entry, not a member API. Never take the approving
    /// identity, destination or list of files from the scheduling caller.
    ///
    /// # Errors
    /// Unconfirmed journal operations must be reconciled on the next pass.
    pub async fn run_once(&self, project: Uuid, now: SystemTime) -> Result<Outcome, StorageError> {
        let Some(row) = self.receipt(project).await? else {
            return Ok(Outcome::Stay);
        };
        if row.switched {
            return Ok(Outcome::Switched);
        }
        let mut step = Step::Selection;
        let attempt: prism3d_contracts::storage::objects_v1::Operation<'_, Outcome> =
            Box::pin(self.attempt(&row, now, &mut step));
        let result = timeout(MAX_MANAGED_MOVE, attempt).await;
        let outcome = match result {
            Ok(Ok(outcome)) => outcome,
            Ok(Err(reason)) => Outcome::Blocked { step, reason },
            Err(_elapsed) => Outcome::Blocked {
                step,
                reason: StorageError::Unavailable,
            },
        };
        let blocked = match outcome {
            Outcome::Switched => return Ok(outcome),
            Outcome::Stay if row.blocked_step.is_none() => return Ok(outcome),
            Outcome::Stay => None,
            Outcome::Blocked { step, .. } => Some(step),
        };
        self.record(&row, blocked, outcome, step).await
    }

    async fn receipt(&self, project: Uuid) -> Result<Option<Approval>, StorageError> {
        metadata(async {
            let mut tx = self.state.pool.read().await.map_err(database)?;
            journal::load(&mut tx, project).await
        })
        .await
    }

    async fn record(
        &self,
        row: &Approval,
        blocked: Option<Step>,
        outcome: Outcome,
        step: Step,
    ) -> Result<Outcome, StorageError> {
        let reported = metadata(row.report(&self.state.pool, blocked)).await;
        if reported == Ok(true) {
            return Ok(outcome);
        }
        // A timeout can occur during working-directory refresh after the
        // authoritative commit. Do not report a durable switch as failed.
        if self
            .receipt(row.project_id)
            .await?
            .is_some_and(|saved| saved.operation_id == row.operation_id && saved.switched)
        {
            return Ok(Outcome::Switched);
        }
        reported?;
        Ok(Outcome::Blocked {
            step,
            reason: StorageError::Conflict,
        })
    }

    async fn attempt(
        &self,
        row: &Approval,
        now: SystemTime,
        step: &mut Step,
    ) -> Result<Outcome, StorageError> {
        let selection = self.selection(row).await?;
        *step = Step::Preview;
        let destination = if let Some(destination) = row.destination_id {
            // The approved rule already fired. Charging the entire estimate
            // against remaining capacity again would strand a partial copy.
            let policy = self
                .port
                .resolve_policy(&self.storage.grant, row.assignment())
                .await?;
            if policy.initial != row.source_id.into()
                || policy.transition.map(|rule| Uuid::from(rule.destination)) != Some(destination)
            {
                return Err(StorageError::Conflict);
            }
            destination
        } else {
            match self.estimate(row, &selection, now).await? {
                TierPreview::Stay => return Ok(Outcome::Stay),
                TierPreview::Blocked { reason, .. } => return Err(reason),
                TierPreview::WouldMove { destination, .. } => destination.into(),
            }
        };
        row.start(&self.state.pool, destination, &selection).await?;
        *step = Step::Copy;
        self.execute(row, destination, &selection.revisions, step)
            .await?;
        Ok(Outcome::Switched)
    }

    async fn execute(
        &self,
        row: &Approval,
        destination: Uuid,
        revisions: &[records::Key],
        step: &mut Step,
    ) -> Result<(), StorageError> {
        let request = Move {
            source_id: row.source_id,
            location_revision: row.location_revision,
            location_id: destination,
        };
        let state = &self.state;
        let lease = state.begin_transfer().map_err(refusal)?;
        let mut tx = state.pool.begin().await.map_err(database)?;
        let prepared = Box::pin(request.copy(
            &mut tx,
            state,
            row.profile_id,
            records::History {
                project: row.project_id,
                approved: Some(revisions),
            },
            lease.clone(),
        ))
        .await
        .map_err(refusal)?
        .ok_or(StorageError::Conflict)?;
        *step = Step::Switch;
        let guard = timeout(STORAGE_TIMEOUT, async {
            self.check(&mut tx, row, true).await?;
            request
                .switch(&mut tx, row.project_id, prepared)
                .await
                .map_err(refusal)?;
            row.finish(&mut tx, destination).await?;
            working::mark(state, &mut tx, row.project_id)
                .await
                .map_err(refusal)?;
            // The owner changes above are still private. Exclude policy
            // edits through commit, but never across copy or backend probes.
            self.port
                .hold_assignment(&self.storage.grant, row.assignment())
                .await
        })
        .await
        .map_err(|_elapsed| StorageError::Unavailable)??;
        // A dispatched COMMIT can still succeed after cancellation. Detach
        // only the commit and its protection, never the copy or refresh.
        tokio::spawn(async move {
            let _hold = guard;
            tx.commit().await.map_err(database)
        })
        .await
        .map_err(|error| {
            tracing::error!(%error, "project tier commit task failed");
            StorageError::Uncertain
        })??;
        working::refresh_committed(state, row.project_id, Some(lease), None).await;
        Ok(())
    }
}
