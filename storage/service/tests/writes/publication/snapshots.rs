use std::sync::{Arc, RwLock};

use prism3d_contracts::snapshots_v1::OwnerAction;
use prism3d_contracts::snapshots_v1::{
    CaptureSet, DatabaseFormat, Header, History, Image, Module, ObjectPin, OwnerCapture,
    OwnerImage, OwnerVersion, PinRequest, Product, RegisteredOwner, Release, ReleaseBuild,
    SchemaVersion, ScopeIssuer, SnapshotBytes, SnapshotError, SnapshotKey, SnapshotStorage,
    StoragePins, StorageScope, bind_scope,
};
use prism3d_contracts::storage::objects_v1::{Content, OwnerId};
use prism3d_snapshots::Config;
use prism3d_storage::registry::{
    PinMode, ReclaimTarget, SnapshotCustody, SnapshotPermit, SnapshotPort,
};
use tokio::sync::Mutex;

use super::reclaim::Coordinator;
use super::*;

#[path = "snapshots/recovery.rs"]
mod recovery;

#[tokio::test]
async fn registry_image_rejects_a_different_lineage_and_does_not_adopt_owner_pins() {
    on_both_engines(async |fixture| {
        use std::os::unix::fs::PermissionsExt;
        let directory = tempfile::Builder::new()
            .permissions(fs::Permissions::from_mode(0o700))
            .tempdir()
            .unwrap();
        let registry = Arc::new(fixture.connect().await);
        let location = registry.register(ROOT, "Primary").await.unwrap().id;
        let owner = Uuid::new_v4().into();
        let (grant, access) = bind_owner(owner);
        let object = published(
            &registry.objects(access),
            &grant,
            request(location, BYTES),
            BYTES,
        )
        .await;
        let host = Handoff::start(&registry).await;
        host.pin(owner, &[object.reference]).await.unwrap();
        let namespace = Uuid::new_v4().into();
        let export = async |lineage| {
            let port = registry.snapshot(
                Config {
                    namespace,
                    directory: directory.path().canonicalize().unwrap(),
                    requirements: vec![],
                },
                lineage,
            );
            let key = SnapshotKey {
                id: Uuid::new_v4().into(),
                ..host.key
            };
            let result = port
                .port
                .capture(&port.grant(key, OwnerAction::Capture), key)
                .await;
            port.port
                .release(&port.grant(key, OwnerAction::Release), key)
                .await
                .unwrap();
            result
        };
        assert_eq!(export(Uuid::new_v4()).await, Err(SnapshotError::Diverged));
        let report = export(registry.installation().await.unwrap().lineage)
            .await
            .unwrap();
        assert_eq!(report.image.owner.module, Module::Storage);
        assert_eq!(report.image.image.schema_version, SchemaVersion(15));
        assert!(report.objects.is_empty());
        assert_eq!(
            host.pin(owner, &[object.reference])
                .await
                .unwrap()
                .objects
                .len(),
            1
        );
    })
    .await;
}

#[derive(Clone, Copy)]
struct Evidence {
    history: History,
    lineage: Uuid,
    mode: PinMode,
    revoked: bool,
}

struct Custody(RwLock<Evidence>);

impl SnapshotCustody for Custody {
    type Guard = ();

    fn hold(&self, _: &StorageScope) -> Result<SnapshotPermit<()>, SnapshotError> {
        let saved = *self.0.read().unwrap();
        if saved.revoked {
            return Err(SnapshotError::Forbidden);
        }
        Ok(SnapshotPermit {
            history: saved.history,
            lineage: saved.lineage,
            mode: saved.mode,
            guard: (),
        })
    }
}

pub(crate) struct Handoff {
    issue: ScopeIssuer<StorageScope>,
    port: SnapshotPort<Custody>,
    custody: Arc<Custody>,
    pub key: SnapshotKey,
}

impl Handoff {
    pub async fn start(registry: &Arc<LocalRegistry>) -> Self {
        let key = SnapshotKey {
            history: History {
                installation: Uuid::new_v4().into(),
                timeline: Uuid::new_v4().into(),
            },
            id: Uuid::new_v4().into(),
        };
        let custody = Arc::new(Custody(RwLock::new(Evidence {
            history: key.history,
            lineage: registry.installation().await.unwrap().lineage,
            mode: PinMode::Capture,
            revoked: false,
        })));
        let (issue, access) = bind_scope();
        let port = registry.snapshots(access, custody.clone());
        Self {
            issue,
            port,
            custody,
            key,
        }
    }

    pub fn restart(&self, registry: &Arc<LocalRegistry>) -> Self {
        let (issue, access) = bind_scope();
        let custody = self.custody.clone();
        custody.0.write().unwrap().mode = PinMode::Reconcile;
        let port = registry.snapshots(access, custody.clone());
        Self {
            issue,
            port,
            custody,
            key: self.key,
        }
    }

    pub async fn pin(
        &self,
        owner: OwnerId,
        objects: &[ObjectRef],
    ) -> Result<StoragePins, SnapshotError> {
        let request = inventory(self.key, owner, objects);
        let grant = self.issue.issue(StorageScope::Pin(request.clone()));
        self.port.pin(&grant, &request).await
    }

    pub async fn open(&self, pin: ObjectPin) -> Result<Box<dyn SnapshotBytes>, SnapshotError> {
        let grant = self.issue.issue(StorageScope::Open { key: self.key, pin });
        self.port.open_object(&grant, self.key, pin).await
    }

    pub async fn release(&self) -> Result<(), SnapshotError> {
        let grant = self.issue.issue(StorageScope::Release(self.key));
        self.port.release(&grant, self.key).await
    }
}

fn inventory(key: SnapshotKey, owner: OwnerId, objects: &[ObjectRef]) -> PinRequest {
    combined(key, (owner, objects), (Uuid::new_v4().into(), &[]))
}

fn combined(
    key: SnapshotKey,
    machines: (OwnerId, &[ObjectRef]),
    observations: (OwnerId, &[ObjectRef]),
) -> PinRequest {
    let header = Header {
        key,
        release: Release {
            product: Product::Printers,
            build: ReleaseBuild([42; 32]),
        },
    };
    let roster = [
        Module::Host,
        Module::Storage,
        Module::Observations,
        Module::Machines,
    ]
    .map(|module| RegisteredOwner {
        module,
        namespace: match module {
            Module::Machines => machines.0,
            Module::Observations => observations.0,
            _ => Uuid::new_v4().into(),
        },
    });
    let captures = roster
        .iter()
        .map(|&registered| OwnerCapture {
            key,
            image: OwnerImage {
                owner: registered,
                image: Image {
                    id: Uuid::new_v4().into(),
                    owner_version: OwnerVersion(1),
                    schema_version: SchemaVersion(1),
                    format: DatabaseFormat::SqliteOnlineBackup,
                    content: Content {
                        bytes: 1,
                        sha256: [0; 32],
                    },
                },
            },
            objects: match registered.module {
                Module::Machines => machines.1.to_vec(),
                Module::Observations => observations.1.to_vec(),
                _ => vec![],
            },
            requirements: vec![],
        })
        .collect();
    CaptureSet::collect(header, &roster, captures)
        .unwrap()
        .pin_request()
        .clone()
}

pub(crate) async fn contents(reader: &mut dyn SnapshotBytes) -> Vec<u8> {
    let mut data = vec![];
    let mut chunk = [0; 7];
    loop {
        let n = reader.read(&mut chunk).await.unwrap();
        if n == 0 {
            return data;
        }
        data.extend_from_slice(&chunk[..n]);
    }
}

#[tokio::test]
async fn a_complete_set_cannot_be_reused_for_another_owner_or_a_different_read() {
    on_both_engines(async |fixture| {
        let registry = Arc::new(fixture.connect().await);
        let location = registry.register(ROOT, "Local").await.unwrap().id;
        let host = Handoff::start(&registry).await;
        let publish = async |owner, data: &'static [u8]| {
            let (grant, access) = bind_owner(owner);
            published(
                &registry.objects(access),
                &grant,
                request(location, data),
                data,
            )
            .await
            .reference
        };
        let machines = Uuid::new_v4().into();
        let observations = Uuid::new_v4().into();
        let movie = publish(machines, b"movie").await;
        let archive = publish(observations, b"archive").await;
        let request = combined(host.key, (machines, &[movie]), (observations, &[archive]));
        let grant = host.issue.issue(StorageScope::Pin(request.clone()));
        let swapped = combined(host.key, (machines, &[archive]), (observations, &[movie]));
        assert_eq!(
            host.port.pin(&grant, &swapped).await,
            Err(SnapshotError::Forbidden)
        );
        let receipt = host.port.pin(&grant, &request).await.unwrap();
        assert_eq!(receipt.objects.len(), 2);
        let movie_pin = receipt
            .objects
            .iter()
            .find(|p| p.version.owner == machines)
            .unwrap();
        let archive_pin = receipt
            .objects
            .iter()
            .find(|p| p.version.owner == observations)
            .unwrap();
        let read = host.issue.issue(StorageScope::Open {
            key: host.key,
            pin: *movie_pin,
        });
        assert_eq!(
            host.port
                .open_object(&read, host.key, *archive_pin)
                .await
                .err(),
            Some(SnapshotError::Forbidden)
        );
        assert_eq!(
            host.port.release(&read, host.key).await,
            Err(SnapshotError::Forbidden)
        );
        let mut stream = host.open(*archive_pin).await.unwrap();
        assert_eq!(contents(&mut *stream).await, b"archive");
        let mut stream = host.open(*movie_pin).await.unwrap();
        assert_eq!(contents(&mut *stream).await, b"movie");
        host.release().await.unwrap();
    })
    .await;
}

#[tokio::test]
async fn empty_receipts_are_durable_and_a_restart_cannot_take_a_different_cut() {
    on_both_engines(async |fixture| {
        let registry = Arc::new(fixture.connect().await);
        let host = Handoff::start(&registry).await;
        let owner = Uuid::new_v4().into();
        let empty = StoragePins {
            key: host.key,
            objects: vec![],
        };
        assert_eq!(host.release().await, Err(SnapshotError::Missing));
        assert_eq!(host.pin(owner, &[]).await, Ok(empty.clone()));
        let reboot = host.restart(&Arc::new(fixture.connect().await));
        assert_eq!(reboot.pin(owner, &[]).await, Ok(empty));
        let request = inventory(host.key, owner, &[]);
        let stale = host.issue.issue(StorageScope::Pin(request.clone()));
        assert_eq!(
            reboot.port.pin(&stale, &request).await,
            Err(SnapshotError::Forbidden)
        );
        let wrong = reboot.issue.issue(StorageScope::Release(host.key));
        assert_eq!(
            reboot.port.pin(&wrong, &request).await,
            Err(SnapshotError::Forbidden)
        );
        reboot.release().await.unwrap();
        reboot.release().await.unwrap();
        assert_eq!(reboot.pin(owner, &[]).await, Err(SnapshotError::Released));
        let mut unknown = reboot;
        unknown.key.id = Uuid::new_v4().into();
        assert_eq!(unknown.pin(owner, &[]).await, Err(SnapshotError::Uncertain));
    })
    .await;
}

#[tokio::test]
async fn independent_pins_outlive_owner_release_and_block_reclaim_until_the_last_reader() {
    on_both_engines(async |fixture| {
        let registry = Arc::new(fixture.connect().await);
        let location = registry.register(ROOT, "Local").await.unwrap().id;
        let owner = Uuid::new_v4().into();
        let (grant, access) = bind_owner(owner);
        let objects = registry.objects(access);
        let original = published(&objects, &grant, request(location, BYTES), BYTES).await;
        let target = ReclaimTarget {
            lineage: registry.installation().await.unwrap().lineage,
            owner,
            location,
            write: original.request.id,
            release: release(original.reference),
        };
        let first = Handoff::start(&registry).await;
        let second = Handoff::start(&registry).await;
        let selection = [original.reference];
        let receipt = first.pin(owner, &selection).await.unwrap();
        second.pin(owner, &selection).await.unwrap();
        let pin = receipt.objects[0];
        assert_eq!(pin.location, location);
        objects.release(&grant, target.release).await.unwrap();
        rejects_open(
            &objects,
            &grant,
            original.reference,
            range(0, 1),
            StorageError::Missing,
        )
        .await;
        let restarted = Arc::new(
            fixture
                .connect()
                .await
                .with_reclaim_coordinator(Box::new(Coordinator(Arc::new(Mutex::new(target))))),
        );
        let first = first.restart(&restarted);
        assert_eq!(first.pin(owner, &selection).await, Ok(receipt));
        let (grant, access) = bind_owner(owner);
        let objects = restarted.objects(access);
        let reclaim = || objects.reclaim_local(&grant, target.release);
        first.release().await.unwrap();
        assert_eq!(first.open(pin).await.err(), Some(SnapshotError::Released));
        assert_eq!(reclaim().await, Err(StorageError::Uncertain));
        let mut reader = second.open(pin).await.unwrap();
        second.release().await.unwrap();
        assert_eq!(reclaim().await, Err(StorageError::Unavailable));
        assert_eq!(contents(&mut *reader).await, BYTES);
        drop(reader);
        reclaim().await.unwrap();
        assert!(candidates(fixture.path(ROOT)).is_empty());
    })
    .await;
}

#[tokio::test]
async fn a_pin_never_substitutes_equal_bytes_and_rechecks_authority_before_each_read() {
    on_both_engines(async |fixture| {
        let registry = Arc::new(fixture.connect().await);
        let location = registry.register(ROOT, "Local").await.unwrap().id;
        let owner = Uuid::new_v4().into();
        let (grant, access) = bind_owner(owner);
        let objects = registry.objects(access);
        let first = published(&objects, &grant, request(location, BYTES), BYTES)
            .await
            .reference;
        let second = published(&objects, &grant, request(location, BYTES), BYTES)
            .await
            .reference;
        let host = Handoff::start(&registry).await;
        let receipt = host.pin(owner, &[first, second]).await.unwrap();
        assert_eq!(host.pin(owner, &[second, first]).await, Ok(receipt.clone()));
        assert_eq!(
            host.pin(owner, &[second]).await,
            Err(SnapshotError::Conflict)
        );
        let pin = receipt.objects[0];
        let mut other = pin;
        other.location = Uuid::new_v4().into();
        assert_eq!(host.open(other).await.err(), Some(SnapshotError::Missing));
        other = pin;
        other.version.reference.content.sha256 = [0; 32];
        assert_eq!(
            host.open(other).await.err(),
            Some(SnapshotError::Unverified)
        );
        other.version.owner = Uuid::new_v4().into();
        assert_eq!(host.open(other).await.err(), Some(SnapshotError::Missing));
        let mut reader = host.open(pin).await.unwrap();
        assert_eq!(reader.read(&mut []).await, Err(SnapshotError::Conflict));
        let evidence = *host.custody.0.read().unwrap();
        host.custody.0.write().unwrap().revoked = true;
        let mut buffer = [0xab; 3];
        assert_eq!(
            reader.read(&mut buffer).await,
            Err(SnapshotError::Forbidden)
        );
        assert_eq!(host.release().await, Err(SnapshotError::Forbidden));
        assert_eq!(buffer, [0xab; 3]);
        *host.custody.0.write().unwrap() = Evidence {
            lineage: Uuid::new_v4(),
            ..evidence
        };
        assert_eq!(reader.read(&mut buffer).await, Err(SnapshotError::Diverged));
        assert_eq!(host.open(pin).await.err(), Some(SnapshotError::Diverged));
        *host.custody.0.write().unwrap() = evidence;
        host.custody.0.write().unwrap().history.timeline = Uuid::new_v4().into();
        assert_eq!(host.release().await, Err(SnapshotError::Diverged));
        *host.custody.0.write().unwrap() = evidence;
        assert_eq!(contents(&mut *reader).await, BYTES);
        host.release().await.unwrap();
        let mut live = objects
            .open_range(&grant, first, range(0, 3))
            .await
            .unwrap();
        assert_eq!(drain(&mut *live).await, b"one");
    })
    .await;
}
