use std::sync::Arc;

use prism3d_contracts::storage::objects_v1::{Operation, OwnerId};
use prism3d_storage::registry::{ReclaimCoordinator, ReclaimFence, ReclaimTarget};
use sqlx::SqlitePool;
use tokio::sync::{Mutex, OwnedMutexGuard};

use super::*;

// Stand in for an independent, exclusive owner/snapshot coordinator. The
// binding comes from the fixture's committed intent, not from the lookup.
#[derive(Clone)]
pub(crate) struct Coordinator(pub(crate) Arc<Mutex<ReclaimTarget>>);

struct Fence(OwnedMutexGuard<ReclaimTarget>);

impl ReclaimFence for Fence {
    fn target(&self) -> ReclaimTarget {
        *self.0
    }
}

impl ReclaimCoordinator for Coordinator {
    fn fence(&self, _: ReclaimTarget) -> Operation<'_, Box<dyn ReclaimFence>> {
        Box::pin(async {
            let guard = self
                .0
                .clone()
                .try_lock_owned()
                .map_err(|_| StorageError::Conflict)?;
            Ok(Box::new(Fence(guard)) as Box<dyn ReclaimFence>)
        })
    }
}

async fn setup(registry: &LocalRegistry) -> (OwnerId, Coordinator, WriteRequest, ReleaseRequest) {
    let lineage = registry.installation().await.unwrap().lineage;
    let location = registry.register(ROOT, "Local").await.unwrap().id;
    let owner = Uuid::new_v4().into();
    let (grant, access) = bind_owner(owner);
    let objects = registry.objects(access);
    let intent = request(location, BYTES);
    let original = published(&objects, &grant, intent, BYTES).await;
    let release = release(original.reference);
    let target = ReclaimTarget {
        lineage,
        owner,
        location,
        write: intent.id,
        release,
    };
    (
        owner,
        Coordinator(Arc::new(Mutex::new(target))),
        intent,
        release,
    )
}

#[tokio::test]
async fn reclaim_requires_both_an_exact_release_and_an_independently_fenced_history() {
    on_both_engines(async |fixture| {
        let registry = fixture.connect().await;
        let (owner, coordinator, intent, release) = setup(&registry).await;
        let path = candidates(fixture.path(ROOT)).pop().unwrap();
        let (grant, access) = bind_owner(owner);
        let objects = registry.objects(access);
        let peer = fixture
            .connect()
            .await
            .with_reclaim_coordinator(Box::new(coordinator.clone()));
        let (other, access) = bind_owner(owner);
        let worker = peer.objects(access);
        assert_eq!(
            worker.reclaim_local(&grant, release).await,
            Err(StorageError::Forbidden)
        );
        assert_eq!(
            worker.reclaim_local(&other, release).await,
            Err(StorageError::Uncertain)
        );
        objects.release(&grant, release).await.unwrap();
        assert_eq!(
            objects.reclaim_local(&grant, release).await,
            Err(StorageError::Uncertain)
        );
        let mut changed = release;
        changed.reference.content.bytes += 1;
        assert_eq!(
            worker.reclaim_local(&other, changed).await,
            Err(StorageError::Conflict)
        );
        let mut pin = coordinator.0.lock().await;
        assert_eq!(
            worker.reclaim_local(&other, release).await,
            Err(StorageError::Conflict)
        );
        let expected = *pin;
        pin.lineage = Uuid::new_v4();
        drop(pin);
        assert_eq!(
            worker.reclaim_local(&other, release).await,
            Err(StorageError::Uncertain)
        );
        // A matching installation ID alone does not verify a restored write.
        *coordinator.0.lock().await = ReclaimTarget {
            write: Uuid::new_v4().into(),
            ..expected
        };
        assert_eq!(
            worker.reclaim_local(&other, release).await,
            Err(StorageError::Uncertain)
        );
        assert_eq!(fs::read(&path).unwrap(), BYTES);
        assert_eq!(
            worker.publish(&other, intent.id).await,
            Ok(release.reference)
        );
        *coordinator.0.lock().await = expected;
        worker.reclaim_local(&other, release).await.unwrap();
        assert!(!path.exists());
    })
    .await;
}

#[tokio::test]
async fn readers_delay_reclaim_and_restart_never_credits_a_second_version() {
    on_both_engines(async |fixture| {
        let registry = fixture
            .connect()
            .await
            .with_local_quota(ROOT, 8192)
            .unwrap();
        let (owner, coordinator, intent, release) = setup(&registry).await;
        let (grant, access) = bind_owner(owner);
        let objects = registry.objects(access);
        let mut reader = objects
            .open_range(&grant, release.reference, range(0, intent.content.bytes))
            .await
            .unwrap();
        let (foreign, access) = bind_owner(Uuid::new_v4().into());
        let other = registry.objects(access);
        let shared = published(&other, &foreign, request(intent.location, BYTES), BYTES).await;
        objects.release(&grant, release).await.unwrap();
        let peer = fixture
            .connect()
            .await
            .with_reclaim_coordinator(Box::new(coordinator.clone()));
        let (key, access) = bind_owner(owner);
        let worker = peer.objects(access);
        assert_eq!(
            worker.reclaim_local(&key, release).await,
            Err(StorageError::Unavailable)
        );
        let next = request(intent.location, BYTES);
        assert_eq!(
            objects.reserve(&grant, next).await,
            Err(StorageError::Capacity)
        );
        assert_eq!(drain(&mut *reader).await, BYTES);
        drop(reader);
        worker.reclaim_local(&key, release).await.unwrap();
        assert_eq!(candidates(fixture.path(ROOT)).len(), 1);
        let mut still_live = other
            .open_range(&foreign, shared.reference, range(0, intent.content.bytes))
            .await
            .unwrap();
        assert_eq!(drain(&mut *still_live).await, BYTES);
        objects.reserve(&grant, next).await.unwrap();
        drop(peer);
        let restarted = fixture
            .connect()
            .await
            .with_reclaim_coordinator(Box::new(coordinator));
        let (key, access) = bind_owner(owner);
        let worker = restarted.objects(access);
        worker.reclaim_local(&key, release).await.unwrap();
        worker.release(&key, release).await.unwrap();
        assert_eq!(
            worker.reserve(&key, intent).await,
            Ok(WriteStatus::Published(release.reference))
        );
        rejects_open(
            &worker,
            &key,
            release.reference,
            range(0, 0),
            StorageError::Missing,
        )
        .await;
        assert_eq!(
            objects
                .reserve(&grant, request(intent.location, BYTES))
                .await,
            Err(StorageError::Capacity)
        );
    })
    .await;
}

#[tokio::test]
async fn a_missing_aliased_or_substituted_file_cannot_start_removal() {
    on_both_engines(async |fixture| {
        let registry = fixture.connect().await;
        let (owner, coordinator, _, release) = setup(&registry).await;
        let root = fixture.path(ROOT);
        let path = candidates(root).pop().unwrap();
        let alias = root.join("alias");
        let registry = registry.with_reclaim_coordinator(Box::new(coordinator));
        let (grant, access) = bind_owner(owner);
        let objects = registry.objects(access);
        objects.release(&grant, release).await.unwrap();
        fs::hard_link(&path, &alias).unwrap();
        assert_eq!(
            objects.reclaim_local(&grant, release).await,
            Err(StorageError::Uncertain)
        );
        assert_eq!(fs::read(&path).unwrap(), BYTES);
        fs::remove_file(&path).unwrap();
        assert_eq!(
            objects.reclaim_local(&grant, release).await,
            Err(StorageError::Uncertain)
        );
        fs::write(&path, BYTES).unwrap();
        assert_eq!(
            objects.reclaim_local(&grant, release).await,
            Err(StorageError::Uncertain)
        );
        assert_eq!(fs::read(&path).unwrap(), BYTES);
        assert_eq!(fs::read(&alias).unwrap(), BYTES);
    })
    .await;
}

struct Rollback(SqlitePool, Coordinator);

impl ReclaimCoordinator for Rollback {
    fn fence(&self, target: ReclaimTarget) -> Operation<'_, Box<dyn ReclaimFence>> {
        Box::pin(async move {
            // Same installation, same publication, but the restored
            // catalog predates Storage's acknowledgement of the release.
            sqlx::query("update storage_writes set release_id = null")
                .execute(&self.0)
                .await
                .unwrap();
            self.1.fence(target).await
        })
    }
}

async fn sqlite_registry(root: &Path) -> (SqlitePool, LocalRegistry) {
    let pool = SqlitePool::connect("sqlite::memory:").await.unwrap();
    let roots = [(ROOT.to_owned(), root.canonicalize().unwrap())].into();
    let registry = LocalRegistry::sqlite(pool.clone(), roots)
        .await
        .unwrap()
        .with_local_quota(ROOT, 4096)
        .unwrap();
    (pool, registry)
}

#[tokio::test]
async fn a_storage_rollback_while_acquiring_the_fence_invalidates_the_selection() {
    let temp = tempfile::tempdir().unwrap();
    let (pool, registry) = sqlite_registry(temp.path()).await;
    let (owner, coordinator, intent, release) = setup(&registry).await;
    let registry = registry.with_reclaim_coordinator(Box::new(Rollback(pool, coordinator)));
    let (grant, access) = bind_owner(owner);
    let objects = registry.objects(access);
    objects.release(&grant, release).await.unwrap();
    assert_eq!(
        objects.reclaim_local(&grant, release).await,
        Err(StorageError::Uncertain)
    );
    let mut reader = objects
        .open_range(&grant, release.reference, range(0, intent.content.bytes))
        .await
        .unwrap();
    assert_eq!(drain(&mut *reader).await, BYTES);
}

#[tokio::test]
async fn an_unconfirmed_removal_intent_leaves_the_original_file_in_place() {
    let temp = tempfile::tempdir().unwrap();
    let (pool, registry) = sqlite_registry(temp.path()).await;
    let (owner, coordinator, _, release) = setup(&registry).await;
    let registry = registry.with_reclaim_coordinator(Box::new(coordinator));
    let (grant, access) = bind_owner(owner);
    let objects = registry.objects(access);
    objects.release(&grant, release).await.unwrap();
    let path = candidates(temp.path()).pop().unwrap();
    sqlx::query(
        "create trigger skip_intent before update of reclaim on storage_writes
         begin select raise(ignore); end",
    )
    .execute(&pool)
    .await
    .unwrap();
    assert_eq!(
        objects.reclaim_local(&grant, release).await,
        Err(StorageError::Uncertain)
    );
    assert_eq!(fs::read(&path).unwrap(), BYTES);
    sqlx::query("drop trigger skip_intent")
        .execute(&pool)
        .await
        .unwrap();
    objects.reclaim_local(&grant, release).await.unwrap();
    assert!(!path.exists());
}

#[tokio::test]
async fn interrupted_removal_rechecks_the_fence_and_commits_credit_with_the_receipt() {
    let temp = tempfile::tempdir().unwrap();
    let (pool, registry) = sqlite_registry(temp.path()).await;
    let (owner, coordinator, intent, release) = setup(&registry).await;
    let registry = registry.with_reclaim_coordinator(Box::new(coordinator.clone()));
    let (grant, access) = bind_owner(owner);
    let objects = registry.objects(access);
    objects.release(&grant, release).await.unwrap();
    let path = candidates(temp.path()).pop().unwrap();
    sqlx::query(
        "create trigger skip_credit before update of charged_bytes on storage_locations
         begin select raise(ignore); end",
    )
    .execute(&pool)
    .await
    .unwrap();
    assert_eq!(
        objects.reclaim_local(&grant, release).await,
        Err(StorageError::Uncertain)
    );
    assert!(!path.exists());
    sqlx::query("drop trigger skip_credit")
        .execute(&pool)
        .await
        .unwrap();
    let next = request(intent.location, BYTES);
    assert_eq!(
        objects.reserve(&grant, next).await,
        Err(StorageError::Capacity)
    );
    let pin = coordinator.0.lock().await;
    assert_eq!(
        objects.reclaim_local(&grant, release).await,
        Err(StorageError::Conflict)
    );
    drop(pin);
    fs::write(&path, BYTES).unwrap();
    assert_eq!(
        objects.reclaim_local(&grant, release).await,
        Err(StorageError::Uncertain)
    );
    assert_eq!(fs::read(&path).unwrap(), BYTES);
    fs::remove_file(path).unwrap();
    sqlx::query(
        "create trigger skip_receipt before update of reclaim on storage_writes
         when new.reclaim = 2 begin select raise(ignore); end",
    )
    .execute(&pool)
    .await
    .unwrap();
    assert_eq!(
        objects.reclaim_local(&grant, release).await,
        Err(StorageError::Uncertain)
    );
    assert_eq!(
        objects.reserve(&grant, next).await,
        Err(StorageError::Capacity)
    );
    sqlx::query("drop trigger skip_receipt")
        .execute(&pool)
        .await
        .unwrap();
    objects.reclaim_local(&grant, release).await.unwrap();
    objects.reserve(&grant, next).await.unwrap();
}
