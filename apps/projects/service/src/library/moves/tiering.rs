//! Owner-approved movement of one complete project. A Storage assignment
//! alone is never permission to enumerate a project or switch its binding.
mod execution;
mod journal;
pub(in crate::library) mod placement;

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use prism3d_contracts::storage::objects_v1::{LocationId, StorageError};
use prism3d_storage::registry::{
    LocalObjects, LocalRegistry, PolicyAssignment, PolicySubject, PolicyVersion, TierPreview,
    TierUnit,
};
use tokio::sync::oneshot;
use uuid::Uuid;

use super::selection::{Selection, database, select};
use super::{ApiError, Library, Transaction, managed::ManagedStorage, store};
use journal::Approval;
pub(in crate::library) use journal::{MoveTotals, move_totals};

// Catalog writes can settle after cancellation. A deadline bounds the
// owner's lock lifetime, not the outcome of a dispatched SQL statement.
async fn metadata<T>(
    work: impl Future<Output = Result<T, StorageError>>,
) -> Result<T, StorageError> {
    tokio::time::timeout(super::STORAGE_TIMEOUT, work)
        .await
        .map_err(|_elapsed| StorageError::Uncertain)?
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, sqlx::Type, serde::Serialize)]
#[serde(rename_all = "snake_case")]
#[repr(i16)]
pub enum ProjectTierStep {
    Selection = 1,
    Preview = 2,
    Copy = 3,
    Switch = 4,
}

/// Safe to report without a project name, file list, paths or caller data.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProjectTierOutcome {
    Stay,
    Switched,
    Blocked {
        step: ProjectTierStep,
        reason: StorageError,
    },
}

/// Writer-only journal status. `destination` is set once copying is admitted;
/// only `switched` acknowledges the authoritative binding change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProjectTierStatus {
    pub assignment: PolicyAssignment,
    pub destination: Option<LocationId>,
    pub switched: bool,
    pub blocked_step: Option<ProjectTierStep>,
}

#[derive(Clone)]
pub struct ProjectTiering {
    state: Library,
    storage: ManagedStorage,
    port: Arc<LocalObjects<Arc<LocalRegistry>>>,
}

#[derive(Clone, Copy)]
struct Writer {
    profile: Uuid,
    project: Uuid,
}

impl ProjectTiering {
    pub(crate) fn new(state: Library) -> Option<Self> {
        let storage = state.managed_storage.clone()?;
        let port = storage.tiers.clone()?;
        Some(Self {
            state,
            storage,
            port,
        })
    }

    /// Recover the Storage edit precondition even if the Projects commit
    /// failed after assigning or withdrawing. An orphan cannot drive a move.
    ///
    /// # Errors
    /// Requires current project write access and a reachable catalog.
    pub async fn assignment(
        &self,
        profile: Uuid,
        project: Uuid,
    ) -> Result<Option<PolicyAssignment>, StorageError> {
        store::writer_location(&self.state.pool, profile, project, false)
            .await
            .map_err(refusal)?;
        metadata(
            self.port
                .policy_assignment(&self.storage.grant, PolicySubject(project)),
        )
        .await
    }

    /// Approve one exact selection. Subsequent membership, hold or content
    /// changes require renewed approval, not a wider background selection.
    ///
    /// # Errors
    /// Rejects stale source or policy revisions and unauthorized selections.
    pub async fn approve(
        &self,
        profile: Uuid,
        project: Uuid,
        location_revision: Uuid,
        previous: Option<PolicyAssignment>,
        policy: PolicyVersion,
    ) -> Result<PolicyAssignment, StorageError> {
        self.commit_approval(
            Writer { profile, project },
            location_revision,
            previous,
            policy,
            None,
        )
        .await
    }

    async fn commit_approval(
        &self,
        Writer { profile, project }: Writer,
        location_revision: Uuid,
        previous: Option<PolicyAssignment>,
        policy: PolicyVersion,
        reviewed: Option<[u8; 32]>,
    ) -> Result<PolicyAssignment, StorageError> {
        let mut tx = self.state.pool.begin().await.map_err(database)?;
        let (source, revision) = store::writer_location(&mut tx, profile, project, true)
            .await
            .map_err(refusal)?;
        if revision != location_revision {
            return Err(StorageError::Conflict);
        }
        let selection = select(&mut tx, &self.storage, project, source, true).await?;
        if reviewed.is_some_and(|fingerprint| fingerprint != selection.fingerprint) {
            return Err(StorageError::Conflict);
        }
        let assignment = metadata(self.port.assign_policy(
            &self.storage.grant,
            PolicySubject(project),
            previous,
            policy,
        ))
        .await?;
        journal::save(&mut tx, assignment, profile, source, revision, &selection).await?;
        tx.commit().await.map_err(database)?;
        Ok(assignment)
    }

    /// Withdraw exactly the observed assignment, including a stale policy.
    ///
    /// # Errors
    /// Rejects lost write access or an assignment changed by another writer.
    pub async fn withdraw(
        &self,
        profile: Uuid,
        assignment: PolicyAssignment,
    ) -> Result<(), StorageError> {
        let project = assignment.subject.0;
        let mut tx = self.state.pool.begin().await.map_err(database)?;
        store::writer_location(&mut tx, profile, project, true)
            .await
            .map_err(refusal)?;
        let saved = journal::load(&mut tx, project).await?;
        let matches = saved
            .as_ref()
            .is_some_and(|row| row.assignment() == assignment);
        let grant = &self.storage.grant;
        match metadata(self.port.unassign_policy(grant, assignment)).await {
            Ok(()) => (),
            Err(StorageError::Conflict) if matches => {
                // A lost Storage reply is not evidence of withdrawal. Only
                // confirmed absence can finish the matching local operation.
                if metadata(self.port.policy_assignment(grant, assignment.subject))
                    .await?
                    .is_some()
                {
                    return Err(StorageError::Conflict);
                }
            }
            Err(error) => return Err(error),
        }
        if matches {
            journal::withdraw(&mut tx, assignment).await?;
        }
        tx.commit().await.map_err(database)
    }

    async fn authorized(
        &self,
        profile: Uuid,
        project: Uuid,
    ) -> Result<Option<Approval>, StorageError> {
        let mut tx = self.state.pool.read().await.map_err(database)?;
        store::writer_location(&mut tx, profile, project, false)
            .await
            .map_err(refusal)?;
        journal::load(&mut tx, project).await
    }

    /// Read the most recent local receipt, not a fresh readiness decision.
    ///
    /// # Errors
    /// Refuses callers without project write access or unavailable history.
    pub async fn status(
        &self,
        profile: Uuid,
        project: Uuid,
    ) -> Result<Option<ProjectTierStatus>, StorageError> {
        Ok(self
            .authorized(profile, project)
            .await?
            .map(|row| ProjectTierStatus {
                assignment: row.assignment(),
                destination: row.destination_id.map(Into::into),
                switched: row.switched,
                blocked_step: row.blocked_step,
            }))
    }

    /// Preview a fresh copy of the approved collection, never crediting
    /// deduplication or assuming that source bytes will be reclaimed.
    ///
    /// # Errors
    /// Refuses unauthorized, stale or inconsistent selections.
    pub async fn preview(
        &self,
        profile: Uuid,
        project: Uuid,
        now: SystemTime,
    ) -> Result<TierPreview, StorageError> {
        let Some(row) = self
            .authorized(profile, project)
            .await?
            .filter(|row| !row.switched)
        else {
            return Ok(TierPreview::Stay);
        };
        let selection = self.selection(&row).await?;
        self.estimate(&row, &selection, now).await
    }

    async fn selection(&self, row: &Approval) -> Result<Selection, StorageError> {
        let mut tx = self.state.pool.read().await.map_err(database)?;
        self.check(&mut tx, row, false).await
    }

    async fn check(
        &self,
        tx: &mut Transaction<'_>,
        row: &Approval,
        lock: bool,
    ) -> Result<Selection, StorageError> {
        let location = store::writer_location(&mut *tx, row.profile_id, row.project_id, lock)
            .await
            .map_err(refusal)?;
        if location != (row.source_id, row.location_revision) {
            return Err(StorageError::Conflict);
        }
        let current = select(tx, &self.storage, row.project_id, row.source_id, lock).await?;
        if !row.matches(&current) {
            return Err(StorageError::Conflict);
        }
        Ok(current)
    }

    async fn estimate(
        &self,
        row: &Approval,
        selection: &Selection,
        now: SystemTime,
    ) -> Result<TierPreview, StorageError> {
        let unit = TierUnit::Collection {
            references: &selection.references,
            eligible_since: selection.eligible_since,
        };
        self.port
            .preview_assignment(&self.storage.grant, row.assignment(), unit, now)
            .await
    }

    /// Wait ten seconds between attempts, rotating past blocked projects;
    /// shutdown waits for the current attempt to finish recording its result.
    pub async fn run(self, mut stop: oneshot::Receiver<()>) {
        let mut cursor = None;
        while tokio::time::timeout(Duration::from_secs(10), &mut stop)
            .await
            .is_err()
        {
            match metadata(journal::next(&self.state.pool, cursor)).await {
                Ok(Some(id)) => {
                    cursor = Some(id);
                    report(self.run_once(id, SystemTime::now()).await);
                }
                Ok(None) => cursor = None,
                Err(error) => tracing::warn!(%error, "could not select project tier work"),
            }
        }
    }
}

fn report(result: Result<ProjectTierOutcome, StorageError>) {
    match result {
        Ok(ProjectTierOutcome::Blocked { step, reason }) => {
            tracing::warn!(?step, %reason, "project tier move deferred");
        }
        Err(error) => tracing::warn!(%error, "project tier journal unavailable"),
        Ok(ProjectTierOutcome::Stay | ProjectTierOutcome::Switched) => (),
    }
}

fn refusal(error: ApiError) -> StorageError {
    use axum::http::StatusCode;
    match error.0 {
        StatusCode::NOT_FOUND => StorageError::Missing,
        StatusCode::CONFLICT => StorageError::Conflict,
        StatusCode::SERVICE_UNAVAILABLE => StorageError::Unavailable,
        _ => StorageError::Uncertain,
    }
}
