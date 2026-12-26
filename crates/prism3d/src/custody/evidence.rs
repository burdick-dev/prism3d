//! Deployment evidence, never reconstructed from SQLx journals or marker
//! files. The trust boundary is a fenced observation, not a credential in
//! an owner database. There is deliberately no permissive default witness.
use prism3d_contracts::snapshots_v1::{
    HandoffScope, History, RegisteredOwner, SnapshotError, SnapshotKey, StorageScope, Timeline,
};
use prism3d_contracts::storage::objects_v1::ObjectId;
use prism3d_storage::registry::{ReclaimTarget, TierReclaimTarget};
use uuid::Uuid;

use super::Session;

/// Only the physical version is given to the independent lookup. In
/// particular, never use the proposed release as its own corroboration.
pub enum Action<'a> {
    Register,
    Backup(HandoffScope),
    Storage(&'a StorageScope),
    Write,
    Retire(ObjectId),
}

/// A restore-sensitive generation, not schema version, owner ID or digest.
/// The deployment must independently detect rollback of the mounted store
/// even when the restored content includes the same installation identifiers.
#[derive(Clone, Copy)]
pub struct Generation {
    pub owner: RegisteredOwner,
    pub expected: Uuid,
    pub mounted: Uuid,
}

/// Each review covers the whole installation, including outstanding work
/// and aliases. Missing evidence must not be represented by an empty set.
#[derive(Clone, Copy, Default)]
pub struct Reconciliation {
    pub links: Option<Timeline>,
    pub holds: Option<Timeline>,
    pub transfers: Option<Timeline>,
    pub pins: Option<Timeline>,
}

/// Fresh, independently committed decision for a single physical version.
/// A switch alone is not a decision to retire the source. A backing decision
/// must also identify the final committed release.
#[derive(Clone, Copy)]
pub enum Decision {
    Protected,
    Released(ReclaimTarget),
    Retired(TierReclaimTarget),
}

#[derive(Clone)]
pub struct Evidence {
    pub history: History,
    pub lineage: Uuid,
    pub generations: Vec<Generation>,
    pub reconciled: Reconciliation,
}

impl Evidence {
    fn complete_for(&self, roster: &[RegisteredOwner]) -> bool {
        let review = self.reconciled;
        self.generations.len() == roster.len()
            && roster
                .iter()
                .all(|owner| self.generations.iter().any(|g| g.owner == *owner))
            && [review.links, review.holds, review.transfers, review.pins]
                .iter()
                .all(|stamp| *stamp == Some(self.history.timeline))
    }
}

pub struct Inspection<G> {
    pub guard: G,
    pub evidence: Evidence,
    pub decision: Option<(History, Decision)>,
}

/// Trusted supervisor boundary outside every restorable owner and catalog.
/// Operations are nonblocking; missing or stale evidence must fail closed.
/// Supply no implementation for a package that cannot meet these guarantees.
pub trait Witness: Send + Sync + 'static {
    type Guard: Send + 'static;

    /// Independently authorize the exact action. Exclude restore, overlapping
    /// releases and policy changes until the guard drops. For retirement
    /// also exclude new references and protections, including late I/O.
    /// Quarantine detected rollbacks durably until rotation and review.
    fn hold(&self, action: Action<'_>) -> Result<Inspection<Self::Guard>, SnapshotError>;

    /// Under the active backup grant, durably reserve a never-used request
    /// ID outside the snapshot journal. Refuse unknown or lost acceptance.
    fn reserve(&self, key: SnapshotKey) -> Result<(), SnapshotError>;

    /// Compare and replace the quarantined timeline under external exclusion.
    /// Invalidate all earlier reviews, releases and permits in that commit.
    fn rotate(&self, old: History, next: Timeline) -> Result<(), SnapshotError>;
}

impl<W: Witness> Session<W> {
    pub(super) fn verify(&self, proof: &Evidence) -> Result<(), SnapshotError> {
        // A later matching read cannot undo an observed rollback. Keep the
        // local fence across rebinds as well as the witness's durable fence.
        let mut quarantine = self
            .quarantine
            .lock()
            .map_err(|_poisoned| SnapshotError::Uncertain)?;
        if self.lineage.is_nil()
            || Uuid::from(self.history.installation).is_nil()
            || Uuid::from(self.history.timeline).is_nil()
        {
            return Err(SnapshotError::Uncertain);
        }
        if *quarantine == Some(self.history)
            || proof.history != self.history
            || proof.lineage != self.lineage
        {
            *quarantine = Some(self.history);
            return Err(SnapshotError::Diverged);
        }
        // A known rollback takes precedence even in a partial inspection.
        if proof
            .generations
            .iter()
            .any(|g| g.expected.is_nil() || g.mounted != g.expected)
        {
            *quarantine = Some(self.history);
            return Err(SnapshotError::Diverged);
        }
        if !proof.complete_for(&self.roster) {
            return Err(SnapshotError::Uncertain);
        }
        Ok(())
    }

    pub(super) fn inspect(
        &self,
        action: Action<'_>,
    ) -> Result<Inspection<W::Guard>, SnapshotError> {
        let current = self.witness.hold(action)?;
        self.verify(&current.evidence)?;
        Ok(current)
    }
}
