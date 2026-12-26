use prism3d_contracts::storage::objects_v1::Operation;
use prism3d_storage::registry::{
    ReclaimCoordinator, ReclaimFence, TierReclaimTarget, TierRetirement,
};
use tokio::sync::OwnedMutexGuard;

use super::super::snapshots::{Handoff, contents};
use super::*;
use TierRetirement::{Backing, Source};

// Independent record of the owner's switch and the version held by a
// simulated snapshot. Never derive the answer from the fence request.
#[derive(Clone)]
struct Keeper(Arc<Mutex<TierReclaimTarget>>);

struct Guard(OwnedMutexGuard<TierReclaimTarget>);

impl ReclaimFence<TierReclaimTarget> for Guard {
    fn target(&self) -> TierReclaimTarget {
        *self.0
    }
}

impl ReclaimCoordinator for Keeper {
    fn fence(&self, _: ReclaimTarget) -> Operation<'_, Box<dyn ReclaimFence>> {
        Box::pin(async { Err(StorageError::Uncertain) })
    }

    fn fence_tier(
        &self,
        _: TierReclaimTarget,
    ) -> Operation<'_, Box<dyn ReclaimFence<TierReclaimTarget>>> {
        Box::pin(async {
            let guard = self
                .0
                .clone()
                .try_lock_owned()
                .map_err(|_| StorageError::Conflict)?;
            Ok(Box::new(Guard(guard)) as Box<dyn ReclaimFence<TierReclaimTarget>>)
        })
    }
}

async fn verified(registry: &LocalRegistry, archive: &Path) -> (CopyCase, Keeper) {
    let case = setup(registry).await;
    let (grant, access) = bind_owner(case.owner);
    let objects = registry.objects(access);
    let request = case.transfer;
    objects
        .reserve_transfer(&grant, request, UNIX_EPOCH + AGE)
        .await
        .unwrap();
    objects.copy_transfer(&grant, request).await.unwrap();
    let file = candidates(archive).pop().unwrap();
    let target = TierReclaimTarget {
        lineage: registry.installation().await.unwrap().lineage,
        owner: case.owner,
        request,
        source_write: case.original.id,
        source: case.original.location,
        destination: case.destination,
        backing: guessed_reference(&file, case.original).object,
        part: Source,
    };
    (case, Keeper(Arc::new(Mutex::new(target))))
}

#[tokio::test]
async fn snapshots_on_opposite_sides_of_a_switch_protect_only_their_captured_placements() {
    on_both_engines(async |fixture| {
        let registry = fixture.connect().await;
        let (case, keeper) = verified(&registry, fixture.path(OTHER)).await;
        let registry = Arc::new(registry.with_reclaim_coordinator(Box::new(keeper.clone())));
        let (grant, access) = bind_owner(case.owner);
        let objects = registry.objects(access);
        let copy = case.transfer;
        let versions = [copy.reference];
        let old = Handoff::start(&registry).await;
        let original = old.pin(case.owner, &versions).await.unwrap();
        assert_eq!(original.objects[0].location, case.original.location);
        objects.switch_transfer(&grant, copy).await.unwrap();
        let new = Handoff::start(&registry).await;
        let moved = new.pin(case.owner, &versions).await.unwrap();
        assert_eq!(moved.objects[0].location, case.destination);
        let release = release(copy.reference);
        objects.release(&grant, release).await.unwrap();
        drop(registry);

        let registry = Arc::new(
            fixture
                .connect()
                .await
                .with_reclaim_coordinator(Box::new(keeper.clone())),
        );
        let old = old.restart(&registry);
        let new = new.restart(&registry);
        let (grant, access) = bind_owner(case.owner);
        let objects = registry.objects(access);
        let retire = |part| objects.reclaim_tier_local(&grant, copy, part);
        assert_eq!(retire(Source).await, Err(StorageError::Uncertain));
        assert_eq!(old.pin(case.owner, &versions).await, Ok(original.clone()));
        let mut reader = old.open(original.objects[0]).await.unwrap();
        assert_eq!(contents(&mut *reader).await, BYTES);
        drop(reader);
        old.release().await.unwrap();
        retire(Source).await.unwrap();
        assert!(candidates(fixture.path(ROOT)).is_empty());
        let backing = Backing(release.id);
        keeper.0.lock().await.part = backing;
        assert_eq!(retire(backing).await, Err(StorageError::Uncertain));
        let mut reader = new.open(moved.objects[0]).await.unwrap();
        new.release().await.unwrap();
        assert_eq!(retire(backing).await, Err(StorageError::Unavailable));
        assert_eq!(contents(&mut *reader).await, BYTES);
        drop(reader);
        retire(backing).await.unwrap();
        assert!(candidates(fixture.path(OTHER)).is_empty());
    })
    .await;
}

#[tokio::test]
async fn retiring_a_source_preserves_the_live_link_and_credits_only_after_the_last_reader() {
    on_both_engines(async |fixture| {
        let registry = single_slot(&fixture)
            .await
            .with_local_quota(ROOT, 4096)
            .unwrap();
        let (case, keeper) = verified(&registry, fixture.path(OTHER)).await;
        let registry = registry.with_reclaim_coordinator(Box::new(keeper.clone()));
        let copy = case.transfer;
        let (grant, access) = bind_owner(case.owner);
        let objects = registry.objects(access);
        let retire = || objects.reclaim_tier_local(&grant, copy, Source);
        assert_eq!(retire().await, Err(StorageError::Conflict));
        let mut reader = objects
            .open_range(&grant, copy.reference, range(4, 5))
            .await
            .unwrap();
        objects.switch_transfer(&grant, copy).await.unwrap();
        let snapshot = keeper.0.lock().await;
        assert_eq!(retire().await, Err(StorageError::Conflict));
        drop(snapshot);
        assert_eq!(retire().await, Err(StorageError::Unavailable));
        let next = request(case.original.location, BYTES);
        assert_eq!(
            objects.reserve(&grant, next).await,
            Err(StorageError::Capacity)
        );
        assert_eq!(drain(&mut *reader).await, b"exact");
        drop(reader);
        retire().await.unwrap();
        assert!(candidates(fixture.path(ROOT)).is_empty());
        assert_eq!(
            objects.reserve(&grant, next).await,
            Ok(WriteStatus::Reserved)
        );
        assert_eq!(
            objects
                .reserve(&grant, request(case.destination, BYTES))
                .await,
            Err(StorageError::Capacity)
        );
        let mut current = objects
            .open_range(&grant, copy.reference, range(0, BYTES.len() as u64))
            .await
            .unwrap();
        assert_eq!(drain(&mut *current).await, BYTES);
        assert_eq!(
            objects.publish(&grant, case.original.id).await,
            Ok(copy.reference)
        );
        assert_eq!(
            objects.transfer_status(&grant, copy).await,
            Ok(TransferStatus::Switched)
        );
        retire().await.unwrap();
        assert_eq!(
            objects
                .reserve(&grant, request(case.original.location, BYTES))
                .await,
            Err(StorageError::Capacity)
        );
    })
    .await;
}

#[tokio::test]
async fn backing_needs_its_own_release_and_fence_even_after_source_retirement() {
    on_both_engines(async |fixture| {
        let registry = single_slot(&fixture).await;
        let (case, keeper) = verified(&registry, fixture.path(OTHER)).await;
        let registry = registry.with_reclaim_coordinator(Box::new(keeper.clone()));
        let copy = case.transfer;
        let (grant, access) = bind_owner(case.owner);
        let objects = registry.objects(access);
        objects.switch_transfer(&grant, copy).await.unwrap();
        let release = release(copy.reference);
        let retire = || objects.reclaim_tier_local(&grant, copy, Backing(release.id));
        objects
            .reclaim_tier_local(&grant, copy, Source)
            .await
            .unwrap();
        assert_eq!(retire().await, Err(StorageError::Conflict));
        let mut reader = objects
            .open_range(&grant, copy.reference, range(0, 3))
            .await
            .unwrap();
        objects.release(&grant, release).await.unwrap();
        assert_eq!(retire().await, Err(StorageError::Uncertain));
        keeper.0.lock().await.part = Backing(release.id);
        assert_eq!(retire().await, Err(StorageError::Unavailable));
        assert_eq!(drain(&mut *reader).await, b"one");
        drop(reader);
        retire().await.unwrap();
        assert!(candidates(fixture.path(OTHER)).is_empty());
        drop(registry);

        let registry = single_slot(&fixture)
            .await
            .with_reclaim_coordinator(Box::new(keeper));
        let (grant, access) = bind_owner(case.owner);
        let objects = registry.objects(access);
        let next = request(case.destination, BYTES);
        objects.reserve(&grant, next).await.unwrap();
        objects
            .reclaim_tier_local(&grant, copy, Backing(release.id))
            .await
            .unwrap();
        assert_eq!(
            objects
                .reserve(&grant, request(case.destination, BYTES))
                .await,
            Err(StorageError::Capacity)
        );
        objects.release(&grant, release).await.unwrap();
        objects.switch_transfer(&grant, copy).await.unwrap();
        rejects_open(
            &objects,
            &grant,
            copy.reference,
            range(0, 0),
            StorageError::Missing,
        )
        .await;
    })
    .await;
}

#[tokio::test]
async fn an_ordinary_release_fence_never_covers_a_tier_retirement() {
    on_both_engines(async |fixture| {
        let registry = fixture.connect().await;
        let (case, _) = verified(&registry, fixture.path(OTHER)).await;
        let target = ReclaimTarget {
            lineage: registry.installation().await.unwrap().lineage,
            owner: case.owner,
            location: case.original.location,
            write: case.original.id,
            release: release(case.transfer.reference),
        };
        let registry =
            registry.with_reclaim_coordinator(Box::new(Coordinator(Arc::new(Mutex::new(target)))));
        let (grant, access) = bind_owner(case.owner);
        let objects = registry.objects(access);
        objects
            .switch_transfer(&grant, case.transfer)
            .await
            .unwrap();
        objects.release(&grant, target.release).await.unwrap();
        assert_eq!(
            objects
                .reclaim_tier_local(&grant, case.transfer, Source)
                .await,
            Err(StorageError::Uncertain)
        );
        assert_eq!(candidates(fixture.path(ROOT)).len(), 1);
    })
    .await;
}

#[tokio::test]
async fn a_stale_fence_or_unverifiable_destination_preserves_the_only_good_copy() {
    on_both_engines(async |fixture| {
        let registry = fixture.connect().await;
        let archive = fixture.path(OTHER);
        let (case, keeper) = verified(&registry, archive).await;
        let copy = case.transfer;
        let (grant, access) = bind_owner(case.owner);
        let objects = registry.objects(access);
        objects.switch_transfer(&grant, copy).await.unwrap();
        assert_eq!(
            objects.reclaim_tier_local(&grant, copy, Source).await,
            Err(StorageError::Uncertain)
        );
        let registry = registry.with_reclaim_coordinator(Box::new(keeper.clone()));
        let (grant, access) = bind_owner(case.owner);
        let objects = registry.objects(access);
        let (foreign, _) = bind_owner(case.owner);
        assert_eq!(
            objects.reclaim_tier_local(&foreign, copy, Source).await,
            Err(StorageError::Forbidden)
        );
        let retire = || objects.reclaim_tier_local(&grant, copy, Source);
        let saved = *keeper.0.lock().await;
        keeper.0.lock().await.backing = Uuid::new_v4().into();
        assert_eq!(retire().await, Err(StorageError::Uncertain));
        *keeper.0.lock().await = saved;
        let offline = archive.with_extension("offline");
        fs::rename(archive, &offline).unwrap();
        assert_eq!(retire().await, Err(StorageError::Unavailable));
        fs::rename(offline, archive).unwrap();
        fs::write(candidates(archive).pop().unwrap(), vec![0; BYTES.len()]).unwrap();
        assert!(retire().await.is_err());
        assert_eq!(
            fs::read(candidates(fixture.path(ROOT)).pop().unwrap()).unwrap(),
            BYTES
        );
    })
    .await;
}

#[tokio::test]
async fn a_crash_after_unlink_resumes_the_original_retirement_without_an_extra_credit() {
    let temp = tempfile::tempdir().unwrap();
    let pool = SqlitePool::connect("sqlite::memory:").await.unwrap();
    let registry = sqlite(&temp, &pool)
        .await
        .with_local_quota(ROOT, 4096)
        .unwrap();
    let (case, keeper) = verified(&registry, &temp.path().join(OTHER)).await;
    let copy = case.transfer;
    let registry = registry.with_reclaim_coordinator(Box::new(keeper.clone()));
    let (grant, access) = bind_owner(case.owner);
    let objects = registry.objects(access);
    objects.switch_transfer(&grant, copy).await.unwrap();
    let retire = || objects.reclaim_tier_local(&grant, copy, Source);
    sqlx::query(
        "create trigger stop before update on storage_transfers begin select raise(ignore); end",
    )
    .execute(&pool)
    .await
    .unwrap();
    assert_eq!(retire().await, Err(StorageError::Uncertain));
    assert_eq!(candidates(&temp.path().join(ROOT)).len(), 1);
    sqlx::raw_sql("drop trigger stop;
        create trigger lost before update of charged_bytes on storage_locations begin select raise(ignore); end")
        .execute(&pool).await.unwrap();
    assert_eq!(retire().await, Err(StorageError::Uncertain));
    assert!(candidates(&temp.path().join(ROOT)).is_empty());
    drop(registry);
    sqlx::query("drop trigger lost")
        .execute(&pool)
        .await
        .unwrap();
    let registry = sqlite(&temp, &pool)
        .await
        .with_local_quota(ROOT, 4096)
        .unwrap()
        .with_reclaim_coordinator(Box::new(keeper.clone()));
    let (grant, access) = bind_owner(case.owner);
    let objects = registry.objects(access);
    let next = request(case.original.location, BYTES);
    assert_eq!(
        objects.reserve(&grant, next).await,
        Err(StorageError::Capacity)
    );
    let hold = keeper.0.lock().await;
    assert_eq!(
        objects.reclaim_tier_local(&grant, copy, Source).await,
        Err(StorageError::Conflict)
    );
    drop(hold);
    objects
        .reclaim_tier_local(&grant, copy, Source)
        .await
        .unwrap();
    objects.reserve(&grant, next).await.unwrap();
    objects
        .reclaim_tier_local(&grant, copy, Source)
        .await
        .unwrap();
    assert_eq!(
        objects
            .reserve(&grant, request(case.original.location, BYTES))
            .await,
        Err(StorageError::Capacity)
    );
}
