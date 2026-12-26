use prism3d_contracts::host::identity_v1::{ProfileId, bind_caller_audience};
use prism3d_storage::registry::{PlacementPolicy, TierTransition, TierTrigger, TransferStatus};
use sea_query::{Expr, ExprTrait, Query};

use super::*;
use crate::database::query_pool;
use crate::printers::timelapses::managed::tests::{Registry, link, moves::Admin, read};
use crate::printers::timelapses::{encode::Movie, fixtures, worker::publish};
use crate::test_database::Database;

async fn mount(disk: &Registry, pool: &Pool) -> (ClipStorage, Arc<LocalRegistry>) {
    let registry = disk.connect(64 * 1024).await;
    let storage = ClipStorage::from_registry(registry.installation().await.unwrap(), &registry);
    ClipStorage::bind(pool, Some(&storage)).await.unwrap();
    (storage, registry)
}

async fn save_policy(
    storage: &ClipStorage,
    registry: &LocalRegistry,
    trigger: TierTrigger,
) -> SavedPolicy {
    let destination = registry.register("archive", "Archive").await.unwrap().id;
    let (issuer, audience) = bind_caller_audience();
    let caller = issuer.issue(ProfileId::from(Uuid::new_v4()));
    let placement = PlacementPolicy {
        initial: storage.location,
        transition: Some(TierTransition {
            destination,
            trigger,
        }),
    };
    registry
        .admin(&Admin(audience))
        .save_policy(&caller, None, "Archive", placement)
        .await
        .unwrap()
}

async fn approve(
    storage: &ClipStorage,
    registry: &LocalRegistry,
    age: Duration,
) -> PolicyAssignment {
    let policy = save_policy(storage, registry, TierTrigger::Age(age)).await;
    storage.select_clip_policy(None, &policy).await.unwrap()
}

async fn capture(storage: &ClipStorage, pool: &Pool) -> Uuid {
    let (clip, revision) = fixtures::clip(pool, b"fixture").await;
    let update = Query::update()
        .table("timelapses")
        .value("state", "processing")
        .value("video", None::<Vec<u8>>)
        .and_where(Expr::col("id").eq(clip))
        .take();
    query_pool!(pool, update, query_with, execute).unwrap();
    let movie = Movie {
        bytes: b"version".to_vec(),
        duration: 1.0,
    };
    publish::original(pool, Some(storage), clip, revision, Ok(movie))
        .await
        .unwrap();
    assert_eq!(read(pool, storage, clip).await, b"version");
    clip
}

async fn status(pool: &Pool, clip: Uuid) -> Option<String> {
    let query = Query::select()
        .column("tier_status")
        .from("timelapse_media")
        .and_where(Expr::col("source_clip").eq(clip))
        .take();
    query_pool!(pool, query, query_scalar_with, fetch_one).unwrap()
}

// Observe the durable report before signaling a graceful stop. Do not
// assume the worker has completed a copy after a fixed number of ticks.
async fn run_until(
    storage: &ClipStorage,
    pool: &Pool,
    clip: Uuid,
    expected: &str,
    now: SystemTime,
) {
    let (stop, signal) = oneshot::channel();
    let objects = storage.tiers.as_ref().unwrap();
    let owner = Clips::new(storage, pool);
    let run = objects.run_tiering(
        &storage.grant,
        &owner,
        Duration::from_millis(10),
        || now,
        signal,
    );
    let observe = async {
        while status(pool, clip).await.as_deref() != Some(expected) {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        stop.send(()).unwrap();
    };
    let (result, ()) = tokio::time::timeout(Duration::from_secs(10), async {
        tokio::join!(run, observe)
    })
    .await
    .unwrap();
    result.unwrap();
}

#[tokio::test]
async fn approved_new_publications_move_at_the_age_boundary_without_retargeting_history() {
    let db = Database::new().await;
    let pool = &db.pool;
    let disk = Registry::new();
    let (storage, registry) = mount(&disk, pool).await;
    let old = capture(&storage, pool).await;
    let age = Duration::from_secs(60);
    let approved = approve(&storage, &registry, age).await;
    let (existing, _) = fixtures::clip(pool, b"legacy").await;
    assert_eq!(storage.migrate_inline(pool).await.unwrap(), 1);
    assert_eq!(status(pool, old).await, None);
    assert_eq!(status(pool, existing).await, None);
    let clip = capture(&storage, pool).await;
    let saved = link(pool, clip).await;
    let owner = Clips::new(&storage, pool);
    let request = owner.next(SystemTime::now()).await.unwrap().unwrap();
    assert_eq!(request.assignment, approved);
    assert_eq!(request.reference.object, saved.2.unwrap().into());
    assert_eq!(owner.next(SystemTime::now()).await.unwrap(), None);
    let due = request.finalized_at + age;
    run_until(
        &storage,
        pool,
        clip,
        "waiting",
        due - Duration::from_nanos(1),
    )
    .await;
    assert_eq!(
        std::fs::read_dir(disk.dir.path().join("archive"))
            .unwrap()
            .count(),
        1
    );
    drop((storage, registry));
    let (storage, _) = mount(&disk, pool).await;
    assert_eq!(
        Clips::new(&storage, pool).next(due).await.unwrap(),
        Some(request)
    );
    run_until(&storage, pool, clip, "switched", due).await;
    assert_eq!(Clips::new(&storage, pool).next(due).await.unwrap(), None);
    assert_eq!(saved, link(pool, clip).await);
    std::fs::rename(
        disk.dir.path().join("media"),
        disk.dir.path().join("offline"),
    )
    .unwrap();
    assert_eq!(read(pool, &storage, clip).await, b"version");
}

#[tokio::test]
async fn capacity_rule_observes_the_shared_budget_and_cannot_select_a_different_primary() {
    let db = Database::new().await;
    let pool = &db.pool;
    let disk = Registry::new();
    let (storage, registry) = mount(&disk, pool).await;
    let mut policy = save_policy(
        &storage,
        &registry,
        TierTrigger::AvailableBytesAtMost(56 * 1024),
    )
    .await;
    policy.placement.initial = Uuid::new_v4().into();
    assert_eq!(
        storage.select_clip_policy(None, &policy).await,
        Err(StorageError::Conflict)
    );
    policy.placement.initial = storage.location;
    let assignment = storage.select_clip_policy(None, &policy).await.unwrap();
    assert_eq!(storage.clip_policy().await.unwrap(), Some(assignment));
    let clip = capture(&storage, pool).await;
    let now = SystemTime::now();
    run_until(&storage, pool, clip, "waiting", now).await;
    // A second owner takes the remaining 4 KiB above the threshold.
    let (grant, access) = bind_owner(Uuid::new_v4().into());
    let peer = registry.objects(access);
    let pending = prism3d_contracts::storage::objects_v1::WriteRequest {
        id: Uuid::new_v4().into(),
        location: storage.location,
        content: prism3d_contracts::storage::objects_v1::Content {
            bytes: 1,
            sha256: [0; 32],
        },
    };
    peer.reserve(&grant, pending).await.unwrap();
    run_until(&storage, pool, clip, "switched", now).await;
    peer.abandon(&grant, pending.id).await.unwrap();
    assert_eq!(read(pool, &storage, clip).await, b"version");
}

#[tokio::test]
async fn changed_assignments_block_existing_intents_and_do_not_starve_new_versions() {
    let db = Database::new().await;
    let pool = &db.pool;
    let disk = Registry::new();
    let (storage, registry) = mount(&disk, pool).await;
    let policy = save_policy(&storage, &registry, TierTrigger::Age(Duration::ZERO)).await;
    let approved = storage.select_clip_policy(None, &policy).await.unwrap();
    let old = capture(&storage, pool).await;
    let different = PolicyAssignment {
        subject: PolicySubject(Uuid::new_v4()),
        ..approved
    };
    assert_eq!(
        storage.withdraw_clip_policy(different).await,
        Err(StorageError::Conflict)
    );
    storage.withdraw_clip_policy(approved).await.unwrap();
    let replacement = storage.select_clip_policy(None, &policy).await.unwrap();
    assert_ne!(approved, replacement);
    let clip = capture(&storage, pool).await;
    let now = SystemTime::now();
    run_until(&storage, pool, old, "blocked:Reserve:Conflict", now).await;
    run_until(&storage, pool, clip, "switched", now).await;
    assert_eq!(read(pool, &storage, old).await, b"version");
    assert_eq!(
        std::fs::read_dir(disk.dir.path().join("archive"))
            .unwrap()
            .count(),
        2
    );
}

#[tokio::test]
async fn an_unavailable_journal_cannot_look_idle_or_confirm_a_move() {
    let db = Database::new().await;
    let pool = &db.pool;
    let disk = Registry::new();
    let (storage, registry) = mount(&disk, pool).await;
    approve(&storage, &registry, Duration::ZERO).await;
    capture(&storage, pool).await;
    let owner = Clips::new(&storage, pool);
    let now = SystemTime::now();
    let request = owner.next(now).await.unwrap().unwrap();

    pool.close().await;
    assert_eq!(owner.next(now).await, Err(StorageError::Uncertain));
    assert!(matches!(
        owner.authorize(request).await,
        Err(StorageError::Uncertain)
    ));
    assert_eq!(
        owner.record(request, TierOutcome::Switched).await,
        Err(StorageError::Uncertain)
    );
}

#[tokio::test]
async fn unrepresentable_transfer_fields_cannot_authorize_or_acknowledge_the_saved_intent() {
    let db = Database::new().await;
    let pool = &db.pool;
    let disk = Registry::new();
    let (storage, registry) = mount(&disk, pool).await;
    approve(&storage, &registry, Duration::ZERO).await;
    let clip = capture(&storage, pool).await;
    let owner = Clips::new(&storage, pool);
    let now = SystemTime::now();
    let request = owner.next(now).await.unwrap().unwrap();
    let mut early = request;
    early.finalized_at = SystemTime::UNIX_EPOCH - Duration::from_secs(1);
    let mut oversized = request;
    oversized.reference.content.bytes = u64::MAX;
    for invalid in [early, oversized] {
        assert!(matches!(
            owner.authorize(invalid).await,
            Err(StorageError::Conflict)
        ));
        assert_eq!(
            owner.record(invalid, TierOutcome::Switched).await,
            Err(StorageError::Conflict)
        );
    }
    assert_eq!(status(pool, clip).await.as_deref(), Some("queued"));
    assert_eq!(
        Clips::new(&storage, pool).next(now).await.unwrap(),
        Some(request)
    );
}

#[tokio::test]
async fn deletion_revokes_new_permits_and_defers_release_until_the_active_move_yields() {
    let db = Database::new().await;
    let pool = &db.pool;
    let disk = Registry::new();
    let (storage, registry) = mount(&disk, pool).await;
    approve(&storage, &registry, Duration::ZERO).await;
    let clip = capture(&storage, pool).await;
    let owner = Clips::new(&storage, pool);
    let request = owner.next(SystemTime::now()).await.unwrap().unwrap();
    let mut stale = request;
    stale.assignment.revision = Uuid::new_v4();
    assert!(owner.authorize(stale).await.unwrap().is_none());
    assert_eq!(
        owner.record(stale, TierOutcome::Switched).await,
        Err(StorageError::Uncertain)
    );
    let permit = owner.authorize(request).await.unwrap().unwrap();
    let delete = Query::delete()
        .from_table("timelapses")
        .and_where(Expr::col("id").eq(clip))
        .take();
    query_pool!(pool, delete, query_with, execute).unwrap();
    storage.replay(pool, None).await.unwrap();
    let range = prism3d_contracts::storage::objects_v1::ByteRange {
        offset: 0,
        length: 1,
    };
    assert!(storage.open(request.reference, range).await.is_ok());
    drop(permit);
    assert!(owner.authorize(request).await.unwrap().is_none());
    storage.replay(pool, None).await.unwrap();
    assert!(matches!(
        storage.open(request.reference, range).await,
        Err(StorageError::Missing)
    ));
}

#[tokio::test]
async fn a_lost_switch_report_is_recovered_without_opening_the_destination_again() {
    let db = Database::new().await;
    let pool = &db.pool;
    let disk = Registry::new();
    let (storage, registry) = mount(&disk, pool).await;
    approve(&storage, &registry, Duration::ZERO).await;
    let clip = capture(&storage, pool).await;
    let now = SystemTime::now();
    let request = Clips::new(&storage, pool).next(now).await.unwrap().unwrap();
    let objects = storage.tiers.as_ref().unwrap();
    let grant = &storage.grant;
    assert_eq!(
        objects.reserve_transfer(grant, request, now).await,
        Ok(Some(TransferStatus::Reserved))
    );
    objects.copy_transfer(grant, request).await.unwrap();
    objects.switch_transfer(grant, request).await.unwrap();
    assert_eq!(status(pool, clip).await.as_deref(), Some("queued"));
    drop((storage, registry));
    let (storage, _) = mount(&disk, pool).await;
    std::fs::rename(
        disk.dir.path().join("archive"),
        disk.dir.path().join("offline"),
    )
    .unwrap();
    let (stop, signal) = oneshot::channel();
    let observe = async {
        while status(pool, clip).await.as_deref() != Some("switched") {
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        stop.send(()).unwrap();
    };
    tokio::time::timeout(Duration::from_secs(25), async {
        tokio::join!(storage.run_clip_tiering(pool, signal), observe)
    })
    .await
    .unwrap();
}
