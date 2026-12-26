//! Private installation backup handoff. Only trusted release composition
//! supplies deployment authority, the complete owner roster and a write fence.
mod capture;
mod image;
mod record;
mod store;

use std::sync::Arc;

use prism3d_contracts::snapshots_v1::*;
use tokio::sync::Mutex;
use uuid::Uuid;

use crate::HostPool;
use record::{Failure, Phase, Record};
use store::Entry;

/// Deployment evidence must be independent of all databases being restored.
/// The guard orders the operation against revocation, restore and replacement
/// of this installation's single coordinator, including through late I/O.
pub trait Deployment: Send + Sync + 'static {
    type Guard: Send;
    type Cut: Send;

    /// Verify current backup policy for the exact scope (also on every read).
    /// Refuse uncertain lineage or any possible rollback of the Host journal.
    fn hold(&self, scope: HandoffScope) -> Result<(History, Self::Guard), SnapshotError>;

    /// Only affirmative independent evidence of non-use permits acceptance.
    /// Missing local state after a restore is not evidence.
    fn confirm_unused(&self, key: SnapshotKey) -> Result<(), SnapshotError>;

    /// Drain and exclude mutations for the entire registered installation,
    /// including reference release, placement and cleanup. Only this guard
    /// may enable Storage's Capture mode, and only for this key.
    fn freeze<'a>(
        &'a self,
        key: SnapshotKey,
        roster: &'a [RegisteredOwner],
    ) -> Operation<'a, Self::Cut>;
}

/// A registered owner that is down stays registered with an unavailable port.
pub struct Participant {
    pub owner: RegisteredOwner,
    pub port: Arc<dyn SnapshotOwner>,
    pub issuer: ScopeIssuer<OwnerScope>,
}

impl Participant {
    fn grant(&self, key: SnapshotKey, action: OwnerAction) -> Grant<OwnerScope> {
        self.issuer.issue(OwnerScope {
            key,
            owner: self.owner.namespace,
            action,
        })
    }
}

/// Storage has separate audiences for its database image and pin custody.
pub struct Pins {
    pub port: Arc<dyn SnapshotStorage>,
    pub issuer: ScopeIssuer<StorageScope>,
}

/// Release-local registration. The Host supplies its own image adapter; the
/// others are private ports, never handles to peer databases.
pub struct Registration {
    pub release: Release,
    pub host: image::HostImage,
    pub peers: Vec<Participant>,
    pub pins: Pins,
}

pub use image::HostImage;

pub struct Coordinator<D> {
    pool: HostPool,
    access: ScopeAccess<HandoffScope>,
    deployment: Arc<D>,
    release: Release,
    roster: Vec<RegisteredOwner>,
    participants: Vec<Participant>,
    pins: Pins,
    // A cancelled capture leaves a committed journal entry. Only the next
    // operation under this gate may conclude that it was interrupted.
    gate: Mutex<()>,
}

impl<D: Deployment> Coordinator<D> {
    /// Create once per installation, with fresh audiences after restart.
    ///
    /// # Errors
    /// Reject missing mandatory owners, duplicate roles or reused namespaces.
    pub fn new(
        pool: HostPool,
        access: ScopeAccess<HandoffScope>,
        deployment: Arc<D>,
        registration: Registration,
    ) -> Result<Self, SnapshotError> {
        let Registration {
            release,
            host,
            mut peers,
            pins,
        } = registration;
        peers.push(host.participant(pool.clone()));
        peers.sort_by_key(|p| Uuid::from(p.owner.namespace));
        let roster: Vec<_> = peers.iter().map(|p| p.owner).collect();
        let modules: std::collections::HashSet<_> = roster.iter().map(|r| r.module).collect();
        let required = match release.product {
            Product::Filament => Module::Filament,
            Product::Projects => Module::Projects,
            Product::Printers | Product::Workshop => Module::Machines,
        };
        if modules.len() != roster.len()
            || roster
                .windows(2)
                .any(|pair| pair[0].namespace == pair[1].namespace)
            || ![
                Module::Host,
                Module::Storage,
                Module::Observations,
                required,
            ]
            .iter()
            .all(|role| modules.contains(role))
        {
            return Err(SnapshotError::Conflict);
        }
        Ok(Self {
            pool,
            access,
            deployment,
            release,
            roster,
            participants: peers,
            pins,
            gate: Mutex::new(()),
        })
    }

    fn admit(
        &self,
        grant: &Grant<HandoffScope>,
        scope: HandoffScope,
    ) -> Result<D::Guard, SnapshotError> {
        self.access.authorize(grant, &scope)?;
        let (history, guard) = self.deployment.hold(scope)?;
        scope.key.check_history(history)?;
        Ok(guard)
    }

    async fn load(&self, key: SnapshotKey) -> Result<Entry, SnapshotError> {
        let entry = Entry::load(&self.pool, key)
            .await?
            .ok_or(SnapshotError::Missing)?;
        entry.record.check(key, &self.roster)?;
        Ok(entry)
    }

    async fn reconcile(
        &self,
        mut entry: Entry,
        target: Option<Artifact>,
    ) -> Result<Status, SnapshotError> {
        match &entry.record.phase {
            Phase::Capturing => {
                entry.record.phase = Phase::Failed(Failure::Interrupted);
                entry.save(&self.pool).await?;
                Ok(Status::Failed(CaptureFailure::Interrupted))
            }
            Phase::Failed(reason) => Ok(reason.status()),
            Phase::Ready(inventory) => {
                let (set, expected) = inventory.restore(entry.record.header(), &self.roster)?;
                let request = set.pin_request().clone();
                let manifest = set
                    .complete(expected)
                    .map_err(|_invalid| SnapshotError::Unverified)?;
                let status = Status::Ready(Box::new(manifest));
                self.verify_ready(&request, &status, target).await?;
                Ok(status)
            }
            Phase::Releasing => Ok(Status::Releasing),
            Phase::Released => Ok(Status::Released),
        }
    }

    async fn verify_ready(
        &self,
        request: &PinRequest,
        status: &Status,
        target: Option<Artifact>,
    ) -> Result<(), SnapshotError> {
        // Reject an unlisted target before probing any owner or pin.
        if let Some(artifact) = target {
            status.check_open(request.key(), artifact)?;
        }
        let Status::Ready(manifest) = status else {
            return Err(SnapshotError::NotReady);
        };
        let actual = self.pin(request).await?;
        verify_receipt(request, status, actual)?;
        self.verify_images(manifest)
            .await
            .map_err(|(_, error)| error)
    }

    async fn finish_release(&self, mut entry: Entry) -> Result<(), SnapshotError> {
        let key = entry.record.header().key;
        match entry.record.phase {
            Phase::Released => return Ok(()),
            Phase::Releasing => (),
            Phase::Capturing | Phase::Failed(_) | Phase::Ready(_) => {
                entry.record.phase = Phase::Releasing;
                entry.save(&self.pool).await?;
            }
        }
        for participant in &self.participants {
            let grant = participant.grant(key, OwnerAction::Release);
            participant.port.release(&grant, key).await?;
        }
        if entry.record.pin_started {
            let grant = self.pins.issuer.issue(StorageScope::Release(key));
            self.pins.port.release(&grant, key).await?;
        }
        entry.record.phase = Phase::Released;
        entry.save(&self.pool).await
    }
}

fn verify_receipt(
    request: &PinRequest,
    status: &Status,
    receipt: StoragePins,
) -> Result<(), SnapshotError> {
    if receipt.key != request.key() || receipt.objects.len() != request.versions().len() {
        return Err(SnapshotError::Unverified);
    }
    let mut seen = std::collections::HashSet::new();
    for pin in receipt.objects {
        if !seen.insert((pin.version.owner, pin.version.reference.object))
            || status
                .check_open(request.key(), Artifact::Object(pin))
                .is_err()
        {
            return Err(SnapshotError::Unverified);
        }
    }
    Ok(())
}

impl<D: Deployment> InstallationSnapshots for Coordinator<D> {
    fn request<'a>(
        &'a self,
        grant: &'a Grant<HandoffScope>,
        key: SnapshotKey,
    ) -> Operation<'a, Status> {
        Box::pin(async move {
            let _gate = self.gate.lock().await;
            let _permit = self.admit(
                grant,
                HandoffScope {
                    key,
                    action: HandoffAction::Request,
                },
            )?;
            match self.load(key).await {
                Ok(entry) => self.reconcile(entry, None).await,
                Err(SnapshotError::Missing) => {
                    self.deployment.confirm_unused(key)?;
                    let header = Header {
                        key,
                        release: self.release,
                    };
                    let entry =
                        Entry::accept(&self.pool, Record::new(header, &self.roster)).await?;
                    self.capture(entry).await
                }
                Err(error) => Err(error),
            }
        })
    }

    fn status<'a>(
        &'a self,
        grant: &'a Grant<HandoffScope>,
        key: SnapshotKey,
    ) -> Operation<'a, Status> {
        Box::pin(async move {
            let scope = HandoffScope {
                key,
                action: HandoffAction::Status,
            };
            if self.gate.try_lock().is_err() {
                let _permit = self.admit(grant, scope)?;
                match self.load(key).await?.record.phase {
                    Phase::Capturing => return Ok(Status::Capturing),
                    Phase::Releasing => return Ok(Status::Releasing),
                    Phase::Failed(_) | Phase::Released | Phase::Ready(_) => (),
                }
            }
            let _gate = self.gate.lock().await;
            let _permit = self.admit(grant, scope)?;
            self.reconcile(self.load(key).await?, None).await
        })
    }

    fn open<'a>(
        &'a self,
        grant: &'a Grant<HandoffScope>,
        key: SnapshotKey,
        artifact: Artifact,
    ) -> Operation<'a, Box<dyn SnapshotBytes>> {
        Box::pin(async move {
            let _gate = self.gate.lock().await;
            let scope = HandoffScope {
                key,
                action: HandoffAction::Open(artifact),
            };
            let _permit = self.admit(grant, scope)?;
            let status = self
                .reconcile(self.load(key).await?, Some(artifact))
                .await?;
            status.check_open(key, artifact)?;
            let reader = match artifact {
                Artifact::Image(image) => self.open_image(key, image).await?,
                Artifact::Object(pin) => {
                    let grant = self.pins.issuer.issue(StorageScope::Open { key, pin });
                    self.pins.port.open_object(&grant, key, pin).await?
                }
            };
            Ok(Box::new(Reader {
                reader,
                scope,
                deployment: self.deployment.clone(),
            }) as Box<dyn SnapshotBytes>)
        })
    }

    fn release<'a>(
        &'a self,
        grant: &'a Grant<HandoffScope>,
        key: SnapshotKey,
    ) -> Operation<'a, ()> {
        Box::pin(async move {
            let _gate = self.gate.lock().await;
            let _permit = self.admit(
                grant,
                HandoffScope {
                    key,
                    action: HandoffAction::Release,
                },
            )?;
            self.finish_release(self.load(key).await?).await
        })
    }
}

struct Reader<D> {
    reader: Box<dyn SnapshotBytes>,
    scope: HandoffScope,
    deployment: Arc<D>,
}

impl<D: Deployment> SnapshotBytes for Reader<D> {
    fn read<'a>(&'a mut self, buffer: &'a mut [u8]) -> Operation<'a, usize> {
        Box::pin(async move {
            let (history, _guard) = self.deployment.hold(self.scope)?;
            self.scope.key.check_history(history)?;
            if buffer.is_empty() {
                return Err(SnapshotError::Conflict);
            }
            self.reader.read(buffer).await
        })
    }
}
