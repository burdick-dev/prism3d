//! Machines selects finalized versions. Storage never enumerates clips and a
//! policy change cannot rewrite the approval saved with a publication.
mod store;
#[cfg(test)]
mod tests;

use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use prism3d_contracts::storage::objects_v1::{Operation, StorageError, bind_owner};
use prism3d_storage::registry::{
    Installation, LocalObjects, LocalRegistry, PolicyAssignment, PolicySubject, PolicyVersion,
    SavedPolicy, TierOutcome, TieringOwner, TransferRequest,
};
use tokio::sync::{OwnedRwLockReadGuard, oneshot};
use uuid::Uuid;

use super::{ClipStorage, MACHINES, Pool, Purpose};
pub(super) use store::journal;

pub(super) type Objects = LocalObjects<Arc<LocalRegistry>>;
const CLIPS: PolicySubject = PolicySubject(MACHINES);
const INTERVAL: Duration = Duration::from_secs(10);

impl ClipStorage {
    /// Give the release's one registry the same process-local grant for
    /// publication, reading, moves and logical retirement.
    #[must_use]
    pub fn from_registry(installation: Installation, registry: &Arc<LocalRegistry>) -> Self {
        let (grant, access) = bind_owner(MACHINES.into());
        let objects = Arc::new(registry.owned_objects(access));
        Self {
            lineage: installation.lineage,
            location: installation.initial,
            port: objects.clone(),
            grant,
            tiers: Some(objects),
            placement: Arc::default(),
        }
    }

    /// Recover the exact approval after restart or an ambiguous edit, even
    /// if the Admin has since changed the rule.
    ///
    /// # Errors
    /// Refuses a missing port or unconfirmed catalog state.
    pub async fn clip_policy(&self) -> Result<Option<PolicyAssignment>, StorageError> {
        self.tiers
            .as_ref()
            .ok_or(StorageError::Unavailable)?
            .policy_assignment(&self.grant, CLIPS)
            .await
    }

    /// Trusted owner configuration for future publications only. The caller
    /// must hold the current Machines administration grant. No backfill.
    ///
    /// # Errors
    /// Refuses a missing port, stale approval or foreign subject.
    pub async fn select_clip_policy(
        &self,
        previous: Option<PolicyAssignment>,
        policy: &SavedPolicy,
    ) -> Result<PolicyAssignment, StorageError> {
        if policy.placement.initial != self.location || policy.placement.transition.is_none() {
            return Err(StorageError::Conflict);
        }
        self.tiers
            .as_ref()
            .ok_or(StorageError::Unavailable)?
            .assign_policy(&self.grant, CLIPS, previous, policy.version)
            .await
    }

    /// Withdraw an exact selection, including one invalidated by an edit.
    ///
    /// # Errors
    /// Refuses a different subject, changed assignment or unavailable registry.
    pub async fn withdraw_clip_policy(
        &self,
        previous: PolicyAssignment,
    ) -> Result<(), StorageError> {
        if previous.subject != CLIPS {
            return Err(StorageError::Conflict);
        }
        self.tiers
            .as_ref()
            .ok_or(StorageError::Unavailable)?
            .unassign_policy(&self.grant, previous)
            .await
    }

    pub(super) async fn assignment_for(
        &self,
        purpose: Purpose,
    ) -> Result<Option<PolicyAssignment>, StorageError> {
        match (&self.tiers, purpose) {
            (None, _) | (_, Purpose::Migrate) => Ok(None),
            (Some(_), _) => self.clip_policy().await,
        }
    }

    /// Supervise one worker per installation. Do not stop the HTTP or
    /// encoder tasks for a temporary journal or Storage outage.
    pub async fn run_clip_tiering(&self, pool: &Pool, mut shutdown: oneshot::Receiver<()>) {
        let Some(objects) = &self.tiers else { return };
        let owner = Clips::new(self, pool);
        loop {
            let (stop, signal) = oneshot::channel();
            let mut worker = Box::pin(objects.run_tiering(
                &self.grant,
                &owner,
                INTERVAL,
                SystemTime::now,
                signal,
            ));
            tokio::select! {
                _ = &mut shutdown => {
                    drop(stop);
                    let _ = worker.await;
                    return;
                }
                result = &mut worker => {
                    tracing::warn!(?result, "restarting clip placement after journal failure");
                }
            }
        }
    }
}

struct Clips<'a> {
    storage: &'a ClipStorage,
    pool: &'a Pool,
    cursor: Mutex<Option<Uuid>>,
}

impl<'a> Clips<'a> {
    fn new(storage: &'a ClipStorage, pool: &'a Pool) -> Self {
        Self {
            storage,
            pool,
            cursor: Mutex::default(),
        }
    }
}

impl TieringOwner for Clips<'_> {
    type Permit = OwnedRwLockReadGuard<()>;

    fn next(&self, _: SystemTime) -> Operation<'_, Option<TransferRequest>> {
        Box::pin(async {
            let cursor = *self
                .cursor
                .lock()
                .map_err(|_poisoned| StorageError::Uncertain)?;
            let request = store::next(self.pool, self.storage.lineage, cursor).await?;
            *self
                .cursor
                .lock()
                .map_err(|_poisoned| StorageError::Uncertain)? = request.map(|r| r.id.into());
            Ok(request)
        })
    }

    fn authorize(&self, request: TransferRequest) -> Operation<'_, Option<Self::Permit>> {
        Box::pin(async move {
            let permit = self
                .storage
                .placement
                .clone()
                .try_read_owned()
                .map_err(|_busy| StorageError::Conflict)?;
            let eligible = store::eligible(self.pool, self.storage.lineage, request).await?;
            Ok(eligible.then_some(permit))
        })
    }

    fn record(&self, request: TransferRequest, outcome: TierOutcome) -> Operation<'_, ()> {
        Box::pin(
            async move { store::record(self.pool, self.storage.lineage, request, outcome).await },
        )
    }
}
