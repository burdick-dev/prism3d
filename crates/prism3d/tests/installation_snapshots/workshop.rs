use std::os::unix::fs::PermissionsExt;
use std::sync::{Arc, OnceLock};

use filament_service::Database as Filament;
use printer_service::database::Engine;
use prism3d_contracts::host::production_access_v1::RecordedSubmitter;
use prism3d_contracts::snapshots_v1::{
    Artifact, ExternalRequirement, Grant, HandoffAction, HandoffScope, History,
    InstallationSnapshots, Operation, Product, RegisteredOwner, Release, ReleaseBuild, ScopeIssuer,
    SnapshotBytes, SnapshotError, SnapshotKey, StorageScope, bind_scope,
};
use prism3d_host::snapshots::{Coordinator, Deployment, HostImage, Pins, Registration};
use prism3d_storage::registry::{LocalRegistry, PinMode, SnapshotCustody, SnapshotPermit};
use project_service::{Database as ProjectDatabase, Pool as Projects};
use sqlx::sqlite::SqliteConnectOptions;
use tempfile::TempDir;
use test_support::{HostDatabase, Postgres, postgres};
use tokio::sync::{OwnedRwLockWriteGuard, RwLock};
use uuid::Uuid;

use crate::common::MachinesDatabase;
use crate::fixture::{Database as Production, owner};
use crate::observations::Archive;

pub(super) const RELEASE: Release = Release {
    product: Product::Workshop,
    build: ReleaseBuild([17; 32]),
};

pub(super) fn point() -> SnapshotKey {
    SnapshotKey {
        history: History {
            installation: Uuid::from_u128(51).into(),
            timeline: Uuid::from_u128(52).into(),
        },
        id: Uuid::from_u128(53).into(),
    }
}

// The test installation has one authorized point, one process and no
// background tasks. The only live writer takes the shared side of this lock.
pub(super) struct Fence {
    lineage: Uuid,
    accepted: OnceLock<()>,
    pub(super) writers: Arc<RwLock<()>>,
}

impl Deployment for Fence {
    type Guard = ();
    type Cut = OwnedRwLockWriteGuard<()>;

    fn hold(&self, scope: HandoffScope) -> Result<(History, ()), SnapshotError> {
        if scope.key != point() {
            return Err(SnapshotError::Forbidden);
        }
        Ok((point().history, ()))
    }

    fn confirm_unused(&self, _: SnapshotKey) -> Result<(), SnapshotError> {
        self.accepted.set(()).map_err(|()| SnapshotError::Uncertain)
    }

    fn freeze<'a>(&'a self, _: SnapshotKey, _: &'a [RegisteredOwner]) -> Operation<'a, Self::Cut> {
        Box::pin(async move {
            self.writers
                .clone()
                .try_write_owned()
                .map_err(|_busy| SnapshotError::Unavailable)
        })
    }
}

impl SnapshotCustody for Fence {
    type Guard = ();

    fn hold(&self, scope: &StorageScope) -> Result<SnapshotPermit<()>, SnapshotError> {
        // Only freeze takes an exclusive lock, and it never queues. Losing
        // the cut before pin acquisition therefore forces reconciliation.
        let mode = match scope {
            StorageScope::Pin(request)
                if request.key() == point() && self.writers.try_read().is_err() =>
            {
                PinMode::Capture
            }
            StorageScope::Pin(_) | StorageScope::Open { .. } | StorageScope::Release(_) => {
                PinMode::Reconcile
            }
        };
        Ok(SnapshotPermit {
            history: point().history,
            lineage: self.lineage,
            mode,
            guard: (),
        })
    }
}

pub(super) struct Workshop {
    pub(super) machines: MachinesDatabase,
    host: HostDatabase,
    storage: Arc<LocalRegistry>,
    production: Production,
    queue: production_service::Store,
    projects: Projects,
    filament: Filament,
    pub(super) archive: Arc<Archive>,
    pub(super) fence: Arc<Fence>,
    pub(super) images: TempDir,
    _files: TempDir,
    _postgres: Vec<Postgres>,
}

// CI selects Machines twice. Put Projects and Production on its
// engine, and the other three owners on the opposite engine.
async fn databases(
    engine: Engine,
    root: &std::path::Path,
) -> (
    HostDatabase,
    Production,
    ProjectDatabase,
    Filament,
    LocalRegistry,
    Vec<Postgres>,
) {
    let managed = root.join("objects");
    tokio::fs::create_dir(&managed).await.unwrap();
    let roots = [("primary".into(), managed)].into();
    match engine {
        Engine::Postgres => {
            let db = postgres().await;
            let pool = sqlx::SqlitePool::connect_with(
                SqliteConnectOptions::new()
                    .filename(root.join("storage.sqlite"))
                    .create_if_missing(true),
            )
            .await
            .unwrap();
            (
                HostDatabase::start_sqlite().await,
                Production::Postgres(postgres().await),
                ProjectDatabase::postgres(db.url.clone()).unwrap(),
                Filament::connect(None, &root.join("filament.sqlite"))
                    .await
                    .unwrap(),
                LocalRegistry::sqlite(pool, roots).await.unwrap(),
                vec![db],
            )
        }
        Engine::Sqlite => {
            let catalog = postgres().await;
            let inventory = postgres().await;
            (
                HostDatabase::start_postgres().await,
                Production::sqlite().await,
                ProjectDatabase::Sqlite(root.join("projects.sqlite")),
                Filament::Postgres(inventory.pool.clone()),
                LocalRegistry::postgres(catalog.pool.clone(), roots)
                    .await
                    .unwrap(),
                vec![catalog, inventory],
            )
        }
    }
}

impl Workshop {
    pub(super) async fn new() -> Self {
        let machines = MachinesDatabase::new().await;
        let files = tempfile::tempdir().unwrap();
        let root = files.path().canonicalize().unwrap();
        let (host, production, projects, filament, storage, databases) =
            databases(machines.pool.engine(), &root).await;
        let queue = production.open().await;
        production
            .seed(RecordedSubmitter {
                profile: Uuid::from_u128(31).into(),
                revision: Uuid::from_u128(32).into(),
            })
            .await;
        filament.migrate().await.unwrap();
        let fence = Arc::new(Fence {
            lineage: storage.installation().await.unwrap().lineage,
            writers: Arc::default(),
            accepted: OnceLock::new(),
        });
        let images = tempfile::Builder::new()
            .permissions(std::fs::Permissions::from_mode(0o700))
            .tempdir()
            .unwrap();
        Self {
            machines,
            host,
            production,
            queue,
            filament,
            fence,
            images,
            projects: Projects::connect(&projects).await.unwrap(),
            archive: Arc::new(Archive::publish(&storage, &root).await),
            storage: Arc::new(storage),
            _files: files,
            _postgres: databases,
        }
    }

    pub(super) fn connect(&self) -> Client {
        let config = |id| HostImage {
            namespace: Uuid::from_u128(id).into(),
            directory: self.images.path().canonicalize().unwrap(),
            requirements: vec![],
        };
        let mut host = config(1);
        host.requirements
            .push(ExternalRequirement::Key(Uuid::from_u128(81).into()));
        let mut filament = config(5);
        filament
            .requirements
            .push(ExternalRequirement::Data(Uuid::from_u128(82).into()));
        let (issuer, access) = bind_scope();
        let registration = Registration {
            release: RELEASE,
            host,
            peers: vec![
                self.storage.snapshot(config(2), self.fence.lineage),
                self.archive.participant(config(3)),
                self.queue.snapshot(config(4)),
                self.filament.snapshot(filament),
                self.machines.pool.snapshot(config(6), None),
                self.projects.snapshot(config(7), None),
            ],
            pins: Pins {
                port: Arc::new(self.storage.snapshots(access, self.fence.clone())),
                issuer,
            },
        };
        let (issuer, access) = bind_scope();
        let port = Coordinator::new(
            self.host.pool.clone(),
            access,
            self.fence.clone(),
            registration,
        )
        .unwrap();
        Client { port, issuer }
    }

    pub(super) async fn change_live_data(&self) {
        let changed = owner!(
            &self.production,
            pool,
            sqlx::query("update plate_requests set copies = copies + 1")
                .execute(pool)
                .await
                .unwrap()
                .rows_affected()
        );
        assert_eq!(changed, 51);
        let update =
            "update filament_inventory_history set revision = revision + 1 returning revision";
        let revision: i64 = match &self.filament {
            Filament::Postgres(pool) => sqlx::query_scalar(update).fetch_one(pool).await.unwrap(),
            Filament::Sqlite(pool) => sqlx::query_scalar(update).fetch_one(pool).await.unwrap(),
        };
        assert_eq!(revision, 1);
        self.archive.unlink(&self.storage).await;
    }
}

pub(super) struct Client {
    pub(super) port: Coordinator<Fence>,
    issuer: ScopeIssuer<HandoffScope>,
}

impl Client {
    pub(super) fn grant(&self, action: HandoffAction) -> Grant<HandoffScope> {
        self.issuer.issue(HandoffScope {
            key: point(),
            action,
        })
    }

    pub(super) async fn open(
        &self,
        artifact: Artifact,
    ) -> Result<Box<dyn SnapshotBytes>, SnapshotError> {
        self.port
            .open(
                &self.grant(HandoffAction::Open(artifact)),
                point(),
                artifact,
            )
            .await
    }
}
