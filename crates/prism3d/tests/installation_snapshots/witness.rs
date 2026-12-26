//! Independent deployment fixture. Restoring an owner, replacing the Host
//! coordinator or losing an RPC response does not restore these records.
use std::collections::HashSet;
use std::sync::{Arc, Mutex};

use prism3d::custody::{
    Action, Decision, Evidence, Generation, Inspection, Reconciliation, Witness,
};
use prism3d_contracts::snapshots_v1::{
    History, Module, RegisteredOwner, SnapshotError, SnapshotId, SnapshotKey, Timeline,
};
use prism3d_contracts::storage::objects_v1::ObjectId;
use tokio::sync::{OwnedRwLockReadGuard, RwLock};
use uuid::Uuid;

use crate::workshop::point;

pub struct Supervisor {
    pub record: Arc<RwLock<Record>>,
    accepted: Mutex<HashSet<SnapshotId>>,
}

pub struct Record {
    pub proof: Evidence,
    pub authorized: bool,
    pub decision: Option<(ObjectId, History, Decision)>,
}

impl Supervisor {
    pub fn new(lineage: Uuid) -> Self {
        use Module::*;
        let history = point().history;
        let generations = [
            (Host, Uuid::from_u128(1)),
            (Storage, Uuid::from_u128(2)),
            (Observations, Uuid::from_u128(3)),
            (Production, Uuid::from_u128(4)),
            (Filament, Uuid::from_u128(5)),
            (Machines, printer_service::database::MACHINES),
            (Projects, project_service::PROJECTS_OWNER),
        ]
        .map(|(module, namespace)| {
            let expected = Uuid::new_v4();
            Generation {
                owner: RegisteredOwner {
                    module,
                    namespace: namespace.into(),
                },
                expected,
                mounted: expected,
            }
        })
        .to_vec();
        let proof = Evidence {
            history,
            lineage,
            generations,
            reconciled: reviewed(history.timeline),
        };
        Self {
            record: Arc::new(RwLock::new(Record {
                proof,
                authorized: true,
                decision: None,
            })),
            accepted: Mutex::default(),
        }
    }
}

pub fn reviewed(timeline: Timeline) -> Reconciliation {
    Reconciliation {
        links: Some(timeline),
        holds: Some(timeline),
        transfers: Some(timeline),
        pins: Some(timeline),
    }
}

impl Witness for Supervisor {
    type Guard = OwnedRwLockReadGuard<Record>;

    fn hold(&self, action: Action<'_>) -> Result<Inspection<Self::Guard>, SnapshotError> {
        let guard = self
            .record
            .clone()
            .try_read_owned()
            .map_err(|_| SnapshotError::Uncertain)?;
        if matches!(action, Action::Backup(_) | Action::Storage(_)) && !guard.authorized {
            return Err(SnapshotError::Forbidden);
        }
        let decision = match action {
            Action::Retire(id) => guard
                .decision
                .filter(|(saved, ..)| id == *saved)
                .map(|(_, history, decision)| (history, decision)),
            _ => None,
        };
        Ok(Inspection {
            evidence: guard.proof.clone(),
            guard,
            decision,
        })
    }

    fn reserve(&self, key: SnapshotKey) -> Result<(), SnapshotError> {
        if !self.accepted.lock().unwrap().insert(key.id) {
            return Err(SnapshotError::Uncertain);
        }
        Ok(())
    }

    fn rotate(&self, old: History, next: Timeline) -> Result<(), SnapshotError> {
        let mut record = self
            .record
            .try_write()
            .map_err(|_| SnapshotError::Conflict)?;
        if record.proof.history != old {
            return Err(SnapshotError::Diverged);
        }
        record.proof.history.timeline = next;
        record.proof.reconciled = Reconciliation::default();
        record.decision = None;
        Ok(())
    }
}
