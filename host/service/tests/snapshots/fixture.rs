use std::collections::HashSet;
use std::sync::{Arc, Mutex};

use prism3d_contracts::snapshots_v1::*;
use prism3d_contracts::storage::objects_v1::{self as objects, ObjectRef, bind_owner};
use prism3d_host::HostPool;
use prism3d_host::snapshots::{Coordinator, Deployment, HostImage, Pins, Registration};
use prism3d_storage::registry::{LocalRegistry, PinMode, SnapshotCustody, SnapshotPermit};
use sha2::{Digest, Sha256};
use tempfile::TempDir;
use test_support::HostDatabase;
use tokio::sync::{Notify, OwnedRwLockWriteGuard, RwLock};
use uuid::Uuid;

#[path = "peer.rs"]
mod peer;

pub const DATA: &[u8] = b"committed session";

pub fn id(n: u128) -> Uuid {
    Uuid::from_u128(n)
}

#[derive(Clone, Copy, Default, PartialEq)]
pub enum Fault {
    #[default]
    None,
    Unavailable,
    Export,
    WrongOwner,
    WrongKey,
    MissingBytes,
    Release,
    Pause,
}

#[derive(Default)]
struct State {
    fault: Mutex<Fault>,
    entered: Notify,
    resume: Notify,
    reference: Mutex<Option<ObjectRef>>,
    images: Mutex<Vec<peer::Saved>>,
}

pub struct Policy {
    history: Mutex<Result<History, SnapshotError>>,
    accepted: Mutex<HashSet<SnapshotId>>,
    writers: Arc<RwLock<()>>,
    lineage: Uuid,
    cut: Arc<Mutex<Option<SnapshotKey>>>,
}

pub struct Cut {
    key: Arc<Mutex<Option<SnapshotKey>>>,
    _writers: OwnedRwLockWriteGuard<()>,
}

impl Drop for Cut {
    fn drop(&mut self) {
        *self.key.lock().unwrap() = None;
    }
}

impl Deployment for Policy {
    type Guard = ();
    type Cut = Cut;

    fn hold(&self, _: HandoffScope) -> Result<(History, ()), SnapshotError> {
        self.history.lock().unwrap().map(|history| (history, ()))
    }

    fn confirm_unused(&self, key: SnapshotKey) -> Result<(), SnapshotError> {
        if self.accepted.lock().unwrap().insert(key.id) {
            Ok(())
        } else {
            Err(SnapshotError::Uncertain)
        }
    }

    fn freeze<'a>(&'a self, key: SnapshotKey, _: &'a [RegisteredOwner]) -> Operation<'a, Cut> {
        Box::pin(async move {
            // Model a deployment that refuses a busy cut rather than waiting
            // for a writer. No clock or scheduling race in the refusal test.
            let guard = self
                .writers
                .clone()
                .try_write_owned()
                .map_err(|_busy| SnapshotError::Unavailable)?;
            *self.cut.lock().unwrap() = Some(key);
            Ok(Cut {
                key: self.cut.clone(),
                _writers: guard,
            })
        })
    }
}

impl SnapshotCustody for Policy {
    type Guard = ();

    fn hold(&self, scope: &StorageScope) -> Result<SnapshotPermit<()>, SnapshotError> {
        let mode = match scope {
            StorageScope::Pin(request) if Some(request.key()) == *self.cut.lock().unwrap() => {
                PinMode::Capture
            }
            _ => PinMode::Reconcile,
        };
        Ok(SnapshotPermit {
            history: (*self.history.lock().unwrap())?,
            lineage: self.lineage,
            mode,
            guard: (),
        })
    }
}

pub struct Client {
    pub port: Coordinator<Policy>,
    pub key: SnapshotKey,
    issuer: ScopeIssuer<HandoffScope>,
}

impl Client {
    pub fn grant(&self, action: HandoffAction) -> Grant<HandoffScope> {
        self.issuer.issue(HandoffScope {
            key: self.key,
            action,
        })
    }
    pub async fn request(&self) -> Result<Status, SnapshotError> {
        self.port
            .request(&self.grant(HandoffAction::Request), self.key)
            .await
    }
    pub async fn status(&self) -> Result<Status, SnapshotError> {
        self.port
            .status(&self.grant(HandoffAction::Status), self.key)
            .await
    }
    pub async fn open(&self, artifact: Artifact) -> Result<Box<dyn SnapshotBytes>, SnapshotError> {
        self.port
            .open(
                &self.grant(HandoffAction::Open(artifact)),
                self.key,
                artifact,
            )
            .await
    }
    pub async fn release(&self) -> Result<(), SnapshotError> {
        self.port
            .release(&self.grant(HandoffAction::Release), self.key)
            .await
    }
}

pub struct Fixture {
    pub key: SnapshotKey,
    pub writers: Arc<RwLock<()>>,
    pub db: HostDatabase,
    pub storage: sqlx::SqlitePool,
    directory: TempDir,
    pub root: TempDir,
    registry: Arc<LocalRegistry>,
    policy: Arc<Policy>,
    state: Arc<State>,
}

impl Fixture {
    pub async fn new() -> Self {
        use std::os::unix::fs::PermissionsExt;
        let directory = tempfile::tempdir().unwrap();
        std::fs::set_permissions(directory.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
        let root = tempfile::tempdir().unwrap();
        let storage = sqlx::SqlitePool::connect("sqlite::memory:").await.unwrap();
        let roots = [("primary".to_owned(), root.path().canonicalize().unwrap())].into();
        let registry = Arc::new(LocalRegistry::sqlite(storage.clone(), roots).await.unwrap());
        let history = History {
            installation: id(51).into(),
            timeline: id(52).into(),
        };
        let writers = Arc::new(RwLock::new(()));
        let policy = Arc::new(Policy {
            history: Mutex::new(Ok(history)),
            accepted: Mutex::default(),
            writers: writers.clone(),
            lineage: registry.installation().await.unwrap().lineage,
            cut: Arc::default(),
        });
        Self {
            key: SnapshotKey {
                history,
                id: id(53).into(),
            },
            writers,
            policy,
            directory,
            registry,
            storage,
            root,
            db: HostDatabase::start().await,
            state: Arc::default(),
        }
    }

    pub fn registration(&self) -> Registration {
        let (issuer, access) = bind_scope();
        let port = Arc::new(self.registry.snapshots(access, self.policy.clone()));
        let peers = [
            (2, Module::Storage),
            (3, Module::Observations),
            (4, Module::Machines),
        ]
        .into_iter()
        .map(|(n, module)| peer::bind(n, module, self.state.clone()))
        .collect();
        Registration {
            release: Release {
                product: Product::Printers,
                build: ReleaseBuild([7; 32]),
            },
            host: HostImage {
                namespace: id(1).into(),
                directory: self.directory.path().canonicalize().unwrap(),
                requirements: vec![
                    ExternalRequirement::Key(id(10).into()),
                    ExternalRequirement::Data(id(11).into()),
                ],
            },
            peers,
            pins: Pins { port, issuer },
        }
    }

    pub fn bind(&self, registration: Registration) -> Result<Client, SnapshotError> {
        let (issuer, access) = bind_scope();
        let port = Coordinator::new(
            self.db.pool.clone(),
            access,
            self.policy.clone(),
            registration,
        )?;
        Ok(Client {
            port,
            issuer,
            key: self.key,
        })
    }

    pub fn connect(&self) -> Client {
        self.bind(self.registration()).unwrap()
    }

    pub fn fault(&self, fault: Fault) {
        *self.state.fault.lock().unwrap() = fault;
    }
    pub fn pause(&self) {
        self.fault(Fault::Pause);
    }
    pub async fn entered(&self) {
        self.state.entered.notified().await;
    }
    pub fn resume(&self) {
        self.fault(Fault::None);
        self.state.resume.notify_one();
    }
    pub fn revoke(&self) {
        *self.policy.history.lock().unwrap() = Err(SnapshotError::Forbidden);
    }
    pub fn diverge(&self) {
        self.policy
            .history
            .lock()
            .unwrap()
            .as_mut()
            .unwrap()
            .timeline = id(234).into();
    }
    pub fn corrupt_image(&self) {
        let path = self
            .directory
            .path()
            .read_dir()
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        let mut data = std::fs::read(&path).unwrap();
        *data.last_mut().unwrap() ^= 1;
        std::fs::write(path, data).unwrap();
    }

    pub async fn set_required(&self, required: bool) {
        match &self.db.pool {
            HostPool::Sqlite(pool) => sqlx::query("update sign_in_policy set required = $1")
                .bind(required)
                .execute(pool)
                .await
                .unwrap()
                .rows_affected(),
            HostPool::Postgres(pool) => sqlx::query("update sign_in_policy set required = $1")
                .bind(required)
                .execute(pool)
                .await
                .unwrap()
                .rows_affected(),
        };
    }

    pub async fn erase_journal(&self) {
        match &self.db.pool {
            HostPool::Sqlite(pool) => sqlx::query("delete from installation_snapshots")
                .execute(pool)
                .await
                .unwrap()
                .rows_affected(),
            HostPool::Postgres(pool) => sqlx::query("delete from installation_snapshots")
                .execute(pool)
                .await
                .unwrap()
                .rows_affected(),
        };
    }

    pub async fn damage_schema(&self) {
        match &self.db.pool {
            HostPool::Sqlite(pool) => sqlx::query("delete from _sqlx_migrations where version = 3")
                .execute(pool)
                .await
                .unwrap()
                .rows_affected(),
            HostPool::Postgres(pool) => {
                sqlx::query("delete from _sqlx_migrations where version = 3")
                    .execute(pool)
                    .await
                    .unwrap()
                    .rows_affected()
            }
        };
    }

    pub async fn assert_required(&self, data: &[u8], format: DatabaseFormat) {
        match &self.db.pool {
            HostPool::Sqlite(_) => {
                assert_eq!(format, DatabaseFormat::SqliteOnlineBackup);
                let copy = tempfile::NamedTempFile::new().unwrap();
                std::fs::write(copy.path(), data).unwrap();
                let db = rusqlite::Connection::open(copy.path()).unwrap();
                let value: bool = db
                    .query_row("select required from sign_in_policy", [], |r| r.get(0))
                    .unwrap();
                assert!(value);
            }
            HostPool::Postgres(pool) => {
                assert_eq!(format, DatabaseFormat::PostgresExport);
                let rows: Vec<(String, serde_json::Value)> = std::str::from_utf8(data)
                    .unwrap()
                    .lines()
                    .map(|line| serde_json::from_str(line).unwrap())
                    .collect();
                let (_, row) = rows
                    .iter()
                    .find(|(name, _)| name == "sign_in_policy")
                    .unwrap();
                let value: bool = sqlx::query_scalar(
                    "select required from json_populate_record(null::sign_in_policy, $1::json)",
                )
                .bind(row.to_string())
                .fetch_one(pool)
                .await
                .unwrap();
                assert!(value);
            }
        }
    }

    pub async fn publish(&self) -> ObjectRef {
        let location = self.registry.register("primary", "Local").await.unwrap().id;
        let (grant, access) = bind_owner(id(3).into());
        let port = self.registry.objects(access);
        let request = objects::WriteRequest {
            id: Uuid::new_v4().into(),
            location,
            content: digest(DATA),
        };
        port.reserve(&grant, request).await.unwrap();
        port.stage(&grant, request.id, &mut Source(DATA))
            .await
            .unwrap();
        port.verify(&grant, request.id).await.unwrap();
        let reference = port.publish(&grant, request.id).await.unwrap();
        *self.state.reference.lock().unwrap() = Some(reference);
        reference
    }

    pub async fn unlink(&self, reference: ObjectRef) {
        let (grant, access) = bind_owner(id(3).into());
        self.registry
            .objects(access)
            .release(
                &grant,
                objects::ReleaseRequest {
                    id: Uuid::new_v4().into(),
                    reference,
                },
            )
            .await
            .unwrap();
        *self.state.reference.lock().unwrap() = None;
    }
}

fn digest(bytes: &[u8]) -> objects::Content {
    objects::Content {
        bytes: bytes.len() as u64,
        sha256: Sha256::digest(bytes).into(),
    }
}

struct Source(&'static [u8]);

impl objects::ByteStream for Source {
    fn read<'a>(&'a mut self, buffer: &'a mut [u8]) -> objects::Operation<'a, usize> {
        Box::pin(async move {
            let n = buffer.len().min(self.0.len());
            let (chunk, rest) = self.0.split_at(n);
            buffer[..n].copy_from_slice(chunk);
            self.0 = rest;
            Ok(n)
        })
    }
}
