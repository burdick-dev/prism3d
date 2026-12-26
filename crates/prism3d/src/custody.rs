//! Private release composition for one installation. No default authority:
//! the split-process packages cannot yet provide independent recovery
//! evidence or fence every writer, and must not install this adapter.
mod evidence;
mod reclaim;

use std::sync::{Arc, Mutex, Weak};

use prism3d_contracts::snapshots_v1::{
    HandoffScope, History, Module, Operation, Product, RegisteredOwner, Release, ScopeAccess,
    SnapshotError, SnapshotKey, StorageScope, Timeline, bind_scope,
};
use prism3d_host::HostPool;
use prism3d_host::snapshots::{
    Coordinator, Deployment, HostImage, Participant, Pins, Registration,
};
use prism3d_storage::registry::{LocalRegistry, PinMode, SnapshotCustody, SnapshotPermit};
use tokio::sync::{OwnedRwLockReadGuard, OwnedRwLockWriteGuard, RwLock};
use uuid::Uuid;

pub use evidence::{Action, Decision, Evidence, Generation, Inspection, Reconciliation, Witness};

/// The installation's actual image adapters, not a list of successful
/// exports. Host and Storage are bound here, never supplied as peer ports.
pub struct Owners {
    pub release: Release,
    pub host: HostImage,
    pub storage: HostImage,
    pub peers: Vec<Participant>,
}

impl Owners {
    fn roster(&self) -> Result<Vec<RegisteredOwner>, SnapshotError> {
        use Module::*;
        let mut roster = vec![
            RegisteredOwner {
                namespace: self.host.namespace,
                module: Host,
            },
            RegisteredOwner {
                namespace: self.storage.namespace,
                module: Storage,
            },
        ];
        roster.extend(self.peers.iter().map(|p| p.owner));
        roster.sort_by_key(|owner| Uuid::from(owner.namespace));
        let required: &[Module] = match self.release.product {
            Product::Printers => &[Host, Storage, Observations, Machines],
            Product::Filament => &[Host, Storage, Observations, Filament],
            Product::Projects => &[Host, Storage, Observations, Projects],
            Product::Workshop => &[
                Host,
                Storage,
                Observations,
                Machines,
                Filament,
                Projects,
                Production,
            ],
        };
        if roster
            .windows(2)
            .any(|pair| pair[0].namespace == pair[1].namespace)
            || roster.len() > required.len()
        {
            return Err(SnapshotError::Conflict);
        }
        if required
            .iter()
            .any(|role| !roster.iter().any(|owner| owner.module == *role))
        {
            return Err(SnapshotError::Unavailable);
        }
        Ok(roster)
    }
}

/// Own the existing registry, never open a second catalog or reader table.
/// The registry's reclaim port has only a weak link to the active session:
/// absent, failed or stopped registration cannot grant a removal fence.
pub struct Installation<W> {
    storage: Arc<LocalRegistry>,
    witness: Arc<W>,
    active: Arc<Mutex<Slot<W>>>,
    lineage: Uuid,
    quarantine: Arc<Mutex<Option<History>>>,
}

// Readers, writers and filesystem workers can outlive the Host port. They
// must drain before replacement, but none can authorize another operation.
struct Slot<W> {
    history: History,
    port: Weak<Coordinator<Session<W>>>,
    session: Weak<Session<W>>,
}

impl<W> Slot<W> {
    fn live(&self) -> Option<Arc<Session<W>>> {
        let _host = self.port.upgrade()?;
        self.session.upgrade()
    }
}

impl<W: Witness> Installation<W> {
    /// Supply the independently provisioned installation history and Storage
    /// lineage, never values discovered by opening a restored catalog.
    #[must_use]
    pub fn new(storage: LocalRegistry, witness: Arc<W>, history: History, lineage: Uuid) -> Self {
        let active = Arc::new(Mutex::new(Slot {
            history,
            port: Weak::new(),
            session: Weak::new(),
        }));
        let coordinator = reclaim::Reclaimer(Arc::clone(&active));
        Self {
            storage: Arc::new(storage.with_reclaim_coordinator(Box::new(coordinator))),
            active,
            witness,
            quarantine: Arc::default(),
            lineage,
        }
    }

    /// Bind ordinary Storage consumers to this same registry.
    #[must_use]
    pub fn storage(&self) -> &Arc<LocalRegistry> {
        &self.storage
    }

    /// The matching issuer stays with trusted deployment admission. No
    /// sign-in cookie, workshop Admin or location role can supply this proof.
    ///
    /// # Errors
    /// Refuse incomplete registration, overlapping coordinators, unknown
    /// custody, or any discrepancy with the independent deployment record.
    pub fn bind(
        &self,
        pool: HostPool,
        access: ScopeAccess<HandoffScope>,
        owners: Owners,
    ) -> Result<Arc<Coordinator<Session<W>>>, SnapshotError> {
        let roster = owners.roster()?;
        let mut active = self
            .active
            .lock()
            .map_err(|_poisoned| SnapshotError::Uncertain)?;
        if active.session.upgrade().is_some() {
            return Err(SnapshotError::Conflict);
        }
        // Provisioning identifiers are fixed for the session. A missing
        // value must not compare equal to another missing value.
        if self.lineage.is_nil()
            || Uuid::from(active.history.installation).is_nil()
            || Uuid::from(active.history.timeline).is_nil()
        {
            return Err(SnapshotError::Uncertain);
        }
        let inspection = self.witness.hold(Action::Register)?;
        let session = Arc::new(Session {
            history: active.history,
            lineage: self.lineage,
            quarantine: self.quarantine.clone(),
            roster,
            witness: self.witness.clone(),
            writers: Arc::default(),
            operations: Arc::default(),
            cut: Arc::default(),
        });
        session.verify(&inspection.evidence)?;
        let (issuer, pins) = bind_scope();
        let mut peers = owners.peers;
        peers.push(self.storage.snapshot(owners.storage, session.lineage));
        let registration = Registration {
            host: owners.host,
            release: owners.release,
            peers,
            pins: Pins {
                port: Arc::new(self.storage.snapshots(pins, session.clone())),
                issuer,
            },
        };
        let port = Arc::new(Coordinator::new(
            pool,
            access,
            session.clone(),
            registration,
        )?);
        active.port = Arc::downgrade(&port);
        active.session = Arc::downgrade(&session);
        Ok(port)
    }

    /// Participate in the same exclusion for owner writes and background
    /// replay. Keep the permit until all dependent work, including I/O, ends.
    ///
    /// # Errors
    /// Refuses a stopped session, stale history or a competing cut/removal.
    pub async fn writer(&self, history: History) -> Result<Writer<W>, SnapshotError> {
        let (session, host) = {
            let active = self
                .active
                .lock()
                .map_err(|_poisoned| SnapshotError::Uncertain)?;
            (
                active.live().ok_or(SnapshotError::Unavailable)?,
                active.port.clone(),
            )
        };
        if history != session.history {
            return Err(SnapshotError::Diverged);
        }
        let permit = session.writers.clone().read_owned().await;
        // A queued writer must not outlive the coordinator that admitted it.
        let _host = host.upgrade().ok_or(SnapshotError::Unavailable)?;
        let lease = session.inspect(Action::Write)?;
        Ok(Writer {
            _writers: permit,
            _lease: lease.guard,
            _session: session,
        })
    }

    /// After draining a divergent installation, atomically invalidate its
    /// history outside the restored stores. Rotation alone grants no access.
    ///
    /// # Errors
    /// Refuse a live session, stale expected history or unconfirmed rotation.
    pub fn rotate(&self, old: History) -> Result<History, SnapshotError> {
        let mut active = self
            .active
            .lock()
            .map_err(|_poisoned| SnapshotError::Uncertain)?;
        if active.session.upgrade().is_some() {
            return Err(SnapshotError::Conflict);
        }
        if active.history != old {
            return Err(SnapshotError::Diverged);
        }
        let timeline = Timeline::from(Uuid::new_v4());
        self.witness.rotate(old, timeline)?;
        active.history.timeline = timeline;
        Ok(active.history)
    }
}

/// An owner write, mutually exclusive with capture and physical retirement.
pub struct Writer<W: Witness> {
    _writers: OwnedRwLockReadGuard<()>,
    _lease: W::Guard,
    _session: Arc<Session<W>>,
}

/// Bound only by `Installation::bind`; never constructed from a backup.
pub struct Session<W> {
    history: History,
    lineage: Uuid,
    quarantine: Arc<Mutex<Option<History>>>,
    roster: Vec<RegisteredOwner>,
    witness: Arc<W>,
    writers: Arc<RwLock<()>>,
    operations: Arc<RwLock<()>>,
    cut: Arc<Mutex<Option<SnapshotKey>>>,
}

pub struct Permit<G> {
    _operations: OwnedRwLockReadGuard<()>,
    _lease: G,
}

pub struct Cut {
    _writers: OwnedRwLockWriteGuard<()>,
    current: Arc<Mutex<Option<SnapshotKey>>>,
}

impl Drop for Cut {
    fn drop(&mut self) {
        // A poisoned gate is never consulted as affirmative evidence.
        if let Ok(mut current) = self.current.lock() {
            *current = None;
        }
    }
}

impl<W: Witness> Session<W> {
    fn permit(&self, action: Action<'_>) -> Result<Permit<W::Guard>, SnapshotError> {
        let operations = self
            .operations
            .clone()
            .try_read_owned()
            .map_err(|_busy| SnapshotError::Unavailable)?;
        let inspection = self.inspect(action)?;
        Ok(Permit {
            _operations: operations,
            _lease: inspection.guard,
        })
    }
}

impl<W: Witness> Deployment for Session<W> {
    type Guard = Permit<W::Guard>;
    type Cut = Cut;

    fn hold(&self, scope: HandoffScope) -> Result<(History, Self::Guard), SnapshotError> {
        Ok((self.history, self.permit(Action::Backup(scope))?))
    }

    fn confirm_unused(&self, key: SnapshotKey) -> Result<(), SnapshotError> {
        self.witness.reserve(key)
    }

    fn freeze<'a>(&'a self, key: SnapshotKey, roster: &'a [RegisteredOwner]) -> Operation<'a, Cut> {
        Box::pin(async move {
            key.check_history(self.history)?;
            if roster != self.roster {
                return Err(SnapshotError::Conflict);
            }
            let writers = self
                .writers
                .clone()
                .try_write_owned()
                .map_err(|_busy| SnapshotError::Unavailable)?;
            *self
                .cut
                .lock()
                .map_err(|_poisoned| SnapshotError::Uncertain)? = Some(key);
            Ok(Cut {
                _writers: writers,
                current: self.cut.clone(),
            })
        })
    }
}

impl<W: Witness> SnapshotCustody for Session<W> {
    type Guard = Permit<W::Guard>;

    fn hold(&self, scope: &StorageScope) -> Result<SnapshotPermit<Self::Guard>, SnapshotError> {
        let guard = self.permit(Action::Storage(scope))?;
        let cut = self
            .cut
            .lock()
            .map_err(|_poisoned| SnapshotError::Uncertain)?;
        let mode = match scope {
            StorageScope::Pin(request) if Some(request.key()) == *cut => PinMode::Capture,
            StorageScope::Pin(_) | StorageScope::Open { .. } | StorageScope::Release(_) => {
                PinMode::Reconcile
            }
        };
        Ok(SnapshotPermit {
            history: self.history,
            lineage: self.lineage,
            mode,
            guard,
        })
    }
}
