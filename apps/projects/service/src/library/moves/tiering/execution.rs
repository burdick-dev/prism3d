use std::time::SystemTime;

use prism3d_contracts::storage::objects_v1::StorageError;
use prism3d_storage::registry::TierPreview;
use tokio::time::timeout;
use uuid::Uuid;

use super::super::{MAX_MANAGED_MOVE, Move, STORAGE_TIMEOUT, records};
use super::{
    Approval, ProjectTierOutcome as Outcome, ProjectTierStep as Step, ProjectTiering, database,
    journal, refusal,
};
use crate::library::working;

impl ProjectTiering {
    /// Trusted worker entry, not a member API. Never take the approving
    /// identity, destination or list of files from the scheduling caller.
    ///
    /// # Errors
    /// Unconfirmed journal operations must be reconciled on the next pass.
    pub async fn run_once(&self, project: Uuid, now: SystemTime) -> Result<Outcome, StorageError> {
        let row = {
            let mut tx = self.state.pool.read().await.map_err(database)?;
            journal::load(&mut tx, project).await?
        };
        let Some(row) = row else {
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
        if row.report(&self.state.pool, blocked).await? {
            return Ok(outcome);
        }
        // A timeout can occur during working-directory refresh after the
        // authoritative commit. Do not report a durable switch as failed.
        let mut tx = self.state.pool.read().await.map_err(database)?;
        if journal::load(&mut tx, project)
            .await?
            .is_some_and(|saved| saved.operation_id == row.operation_id && saved.switched)
        {
            return Ok(Outcome::Switched);
        }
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
            // The owner changes above are still private. Exclude policy
            // edits through commit, but never across copy or backend probes.
            self.port
                .hold_assignment(&self.storage.grant, row.assignment())
                .await
        })
        .await
        .map_err(|_elapsed| StorageError::Unavailable)??;
        working::commit_guarded(state, tx, row.project_id, Some(lease), None, guard)
            .await
            .map_err(refusal)
    }
}
