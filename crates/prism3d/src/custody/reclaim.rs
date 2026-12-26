//! The release excludes new protections. Storage independently rechecks
//! the journal, physical pin table, transfer state and reader/file locks.
use std::sync::{Arc, Mutex};

use prism3d_contracts::snapshots_v1::Module;
use prism3d_contracts::storage::objects_v1::{ObjectId, Operation, OwnerId, StorageError};
use prism3d_storage::registry::{
    ReclaimCoordinator, ReclaimFence, ReclaimTarget, TierReclaimTarget, TierRetirement,
};
use tokio::sync::OwnedRwLockWriteGuard;
use uuid::Uuid;

use super::{Action, Decision, Session, Slot, Witness};

pub(super) struct Reclaimer<W>(pub Arc<Mutex<Slot<W>>>);

struct Fence<T, W: Witness> {
    target: T,
    _writers: OwnedRwLockWriteGuard<()>,
    _operations: OwnedRwLockWriteGuard<()>,
    _lease: W::Guard,
    // Keep the slot occupied even if Host is dropped while an unlink runs.
    _session: Arc<Session<W>>,
}

impl<T: Copy + Send, W: Witness> ReclaimFence<T> for Fence<T, W> {
    fn target(&self) -> T {
        self.target
    }
}

impl<W: Witness> Reclaimer<W> {
    fn protect<T: Copy + Send + 'static>(
        &self,
        owner: OwnerId,
        lineage: Uuid,
        physical: ObjectId,
        select: impl FnOnce(Decision) -> Option<T>,
    ) -> Result<Box<dyn ReclaimFence<T>>, StorageError> {
        let session = self
            .0
            .lock()
            .map_err(|_poisoned| StorageError::Uncertain)?
            .live()
            .ok_or(StorageError::Uncertain)?;
        let operations = session
            .operations
            .clone()
            .try_write_owned()
            .map_err(|_busy| StorageError::Conflict)?;
        let writers = session
            .writers
            .clone()
            .try_write_owned()
            .map_err(|_busy| StorageError::Conflict)?;
        if lineage != session.lineage
            || !session.roster.iter().any(|entry| {
                entry.namespace == owner
                    && matches!(
                        entry.module,
                        Module::Machines | Module::Projects | Module::Observations
                    )
            })
        {
            return Err(StorageError::Uncertain);
        }
        let proof = session
            .inspect(Action::Retire(physical))
            .map_err(|_unknown| StorageError::Uncertain)?;
        let (history, decision) = proof.decision.ok_or(StorageError::Uncertain)?;
        if history != session.history {
            return Err(StorageError::Uncertain);
        }
        if matches!(decision, Decision::Protected) {
            return Err(StorageError::Conflict);
        }
        let target = select(decision).ok_or(StorageError::Uncertain)?;
        Ok(Box::new(Fence {
            target,
            _writers: writers,
            _operations: operations,
            _lease: proof.guard,
            _session: session,
        }))
    }
}

impl<W: Witness> ReclaimCoordinator for Reclaimer<W> {
    fn fence(&self, target: ReclaimTarget) -> Operation<'_, Box<dyn ReclaimFence>> {
        Box::pin(async move {
            self.protect(
                target.owner,
                target.lineage,
                target.release.reference.object,
                |decision| match decision {
                    Decision::Released(saved) if saved == target => Some(saved),
                    Decision::Protected | Decision::Released(_) | Decision::Retired(_) => None,
                },
            )
        })
    }

    fn fence_tier(
        &self,
        target: TierReclaimTarget,
    ) -> Operation<'_, Box<dyn ReclaimFence<TierReclaimTarget>>> {
        Box::pin(async move {
            let physical = match target.part {
                TierRetirement::Source => target.request.reference.object,
                TierRetirement::Backing(_) => target.backing,
            };
            self.protect(
                target.owner,
                target.lineage,
                physical,
                |decision| match decision {
                    Decision::Retired(saved) if saved == target => Some(saved),
                    Decision::Protected | Decision::Released(_) | Decision::Retired(_) => None,
                },
            )
        })
    }
}
