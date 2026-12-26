use std::sync::Arc;
use std::time::{Duration, UNIX_EPOCH};

use prism3d_contracts::host::identity_v1::{ProfileId, bind_caller_audience};
use prism3d_contracts::storage::objects_v1::{LocationId, OwnerId};
use prism3d_storage::registry::{
    PlacementPolicy, PolicySubject, ReclaimTarget, TierTransition, TierTrigger, TransferRequest,
    TransferStatus,
};
use sqlx::SqlitePool;
use tokio::sync::Mutex;

use super::super::s3::Host;
use super::reclaim::Coordinator;
use super::*;

#[path = "retirement.rs"]
mod retirement;
#[path = "switch.rs"]
mod switch;
#[path = "worker.rs"]
pub(super) mod worker;

const AGE: Duration = Duration::from_secs(60);

async fn single_slot(fixture: &super::super::common::Fixture) -> LocalRegistry {
    fixture
        .connect()
        .await
        .with_local_quota(OTHER, 4096)
        .unwrap()
}

struct CopyCase {
    owner: OwnerId,
    transfer: TransferRequest,
    destination: LocationId,
    original: WriteRequest,
}

async fn setup(registry: &LocalRegistry) -> CopyCase {
    let source = registry.register(ROOT, "Source").await.unwrap().id;
    let destination = registry.register(OTHER, "Archive").await.unwrap().id;
    let (issuer, audience) = bind_caller_audience();
    let caller = issuer.issue(ProfileId::from(Uuid::new_v4()));
    let policy = PlacementPolicy {
        initial: source,
        transition: Some(TierTransition {
            destination,
            trigger: TierTrigger::Age(AGE),
        }),
    };
    let saved = registry
        .admin(&Host(audience))
        .save_policy(&caller, None, "Archive", policy)
        .await
        .unwrap();
    let owner = Uuid::new_v4().into();
    let (grant, access) = bind_owner(owner);
    let objects = registry.objects(access);
    let key = PolicySubject(Uuid::new_v4());
    let assignment = objects
        .assign_policy(&grant, key, None, saved.version)
        .await
        .unwrap();
    let original = request(source, BYTES);
    let reference = published(&objects, &grant, original, BYTES).await.reference;
    let transfer = TransferRequest {
        id: Uuid::new_v4().into(),
        assignment,
        reference,
        finalized_at: UNIX_EPOCH,
    };
    CopyCase {
        owner,
        transfer,
        destination,
        original,
    }
}

#[tokio::test]
async fn transfer_reopens_the_same_private_copy_without_switching_or_charging_twice() {
    on_both_engines(async |fixture| {
        let registry = single_slot(&fixture).await;
        let case = setup(&registry).await;
        let copy = case.transfer;
        let due = UNIX_EPOCH + AGE;
        let (grant, access) = bind_owner(case.owner);
        let objects = registry.objects(access);
        assert_eq!(
            objects.reserve_transfer(&grant, copy, UNIX_EPOCH).await,
            Ok(None)
        );
        assert_eq!(
            objects.transfer_status(&grant, copy).await,
            Err(StorageError::Missing)
        );
        assert_eq!(
            objects.reserve_transfer(&grant, copy, due).await,
            Ok(Some(TransferStatus::Reserved))
        );
        drop(registry);

        let registry = single_slot(&fixture).await;
        let (grant, access) = bind_owner(case.owner);
        let objects = registry.objects(access);
        assert_eq!(
            objects.reserve_transfer(&grant, copy, due).await,
            Ok(Some(TransferStatus::Reserved))
        );
        let mut reader = objects
            .open_range(&grant, copy.reference, range(0, BYTES.len() as u64))
            .await
            .unwrap();
        objects.copy_transfer(&grant, copy).await.unwrap();
        assert_eq!(
            objects.transfer_status(&grant, copy).await,
            Ok(TransferStatus::Verified)
        );
        assert_eq!(drain(&mut *reader).await, BYTES);
        let files = candidates(fixture.path(OTHER));
        assert_eq!(files.len(), 1);
        assert_eq!(fs::read(&files[0]).unwrap(), BYTES);
        drop(reader);
        drop(registry);

        let registry = single_slot(&fixture).await;
        let (grant, access) = bind_owner(case.owner);
        let objects = registry.objects(access);
        assert_eq!(
            objects.reserve_transfer(&grant, copy, due).await,
            Ok(Some(TransferStatus::Verified))
        );
        objects.copy_transfer(&grant, copy).await.unwrap();
        assert_eq!(candidates(fixture.path(OTHER)), files);
        assert_eq!(
            objects
                .reserve(&grant, request(case.destination, b""))
                .await,
            Err(StorageError::Capacity)
        );
        fs::rename(
            fixture.path(OTHER),
            fixture.path(OTHER).with_extension("offline"),
        )
        .unwrap();
        let mut live = objects
            .open_range(&grant, copy.reference, range(0, BYTES.len() as u64))
            .await
            .unwrap();
        assert_eq!(drain(&mut *live).await, BYTES);
        assert_eq!(
            objects.publish(&grant, case.original.id).await,
            Ok(copy.reference)
        );
    })
    .await;
}

#[tokio::test]
async fn transfer_rejects_changed_inputs_and_a_withdrawn_assignment() {
    on_both_engines(async |fixture| {
        let registry = fixture.connect().await;
        let case = setup(&registry).await;
        let copy = case.transfer;
        let (grant, access) = bind_owner(case.owner);
        let objects = registry.objects(access);
        let (wrong, _) = bind_owner(case.owner);
        let due = UNIX_EPOCH + AGE;
        assert_eq!(
            objects.reserve_transfer(&wrong, copy, due).await,
            Err(StorageError::Forbidden)
        );
        let mut changed = copy;
        changed.id = case.original.id;
        assert_eq!(
            objects.reserve_transfer(&grant, changed, due).await,
            Err(StorageError::Conflict)
        );
        objects.reserve_transfer(&grant, copy, due).await.unwrap();
        changed = copy;
        changed.reference.content.bytes += 1;
        assert_eq!(
            objects.copy_transfer(&grant, changed).await,
            Err(StorageError::Conflict)
        );
        changed = copy;
        changed.finalized_at += Duration::from_nanos(1);
        assert_eq!(
            objects.transfer_status(&grant, changed).await,
            Err(StorageError::Conflict)
        );
        assert_eq!(
            objects.stage(&grant, copy.id, &mut Slice(BYTES)).await,
            Err(StorageError::Conflict)
        );
        assert_eq!(
            objects.abandon(&grant, copy.id).await,
            Err(StorageError::Conflict)
        );
        objects
            .unassign_policy(&grant, copy.assignment)
            .await
            .unwrap();
        assert_eq!(
            objects.copy_transfer(&grant, copy).await,
            Err(StorageError::Conflict)
        );
        assert_eq!(
            objects.transfer_status(&grant, copy).await,
            Ok(TransferStatus::Reserved)
        );
        assert!(candidates(fixture.path(OTHER)).is_empty());
    })
    .await;
}

#[tokio::test]
async fn concurrent_retries_share_the_last_slot_and_never_publish_the_copy() {
    on_both_engines(async |fixture| {
        let first = single_slot(&fixture).await;
        let second = single_slot(&fixture).await;
        let case = setup(&first).await;
        let copy = case.transfer;
        let (left, access) = bind_owner(case.owner);
        let a = first.objects(access);
        let (right, access) = bind_owner(case.owner);
        let b = second.objects(access);
        let (one, two) = tokio::join!(
            a.reserve_transfer(&left, copy, UNIX_EPOCH + AGE),
            b.reserve_transfer(&right, copy, UNIX_EPOCH + AGE)
        );
        assert_eq!(one, Ok(Some(TransferStatus::Reserved)));
        assert_eq!(two, Ok(Some(TransferStatus::Reserved)));
        b.copy_transfer(&right, copy).await.unwrap();
        let files = candidates(fixture.path(OTHER));
        assert_eq!(files.len(), 1);
        let candidate = guessed_reference(&files[0], case.original);
        assert_ne!(candidate.object, copy.reference.object);
        rejects_open(&a, &left, candidate, range(0, 0), StorageError::Missing).await;
        assert_eq!(a.publish(&left, copy.id).await, Err(StorageError::Conflict));
        assert_eq!(
            a.transfer_status(&left, copy).await,
            Ok(TransferStatus::Verified)
        );
    })
    .await;
}

#[tokio::test]
async fn competing_transfer_ids_never_leave_a_second_charge() {
    on_both_engines(async |fixture| {
        let registry = fixture
            .connect()
            .await
            .with_local_quota(OTHER, 8192)
            .unwrap();
        let case = setup(&registry).await;
        let (grant, access) = bind_owner(case.owner);
        let objects = registry.objects(access);
        let one = case.transfer;
        let two = TransferRequest {
            id: Uuid::new_v4().into(),
            ..one
        };
        let (winner, loser) = match tokio::join!(
            objects.reserve_transfer(&grant, one, UNIX_EPOCH + AGE),
            objects.reserve_transfer(&grant, two, UNIX_EPOCH + AGE)
        ) {
            (Ok(Some(TransferStatus::Reserved)), Err(StorageError::Conflict)) => (one, two),
            (Err(StorageError::Conflict), Ok(Some(TransferStatus::Reserved))) => (two, one),
            result => panic!("expected one charged copy: {result:?}"),
        };
        assert_eq!(
            objects.transfer_status(&grant, loser).await,
            Err(StorageError::Missing)
        );
        objects.copy_transfer(&grant, winner).await.unwrap();
        assert_eq!(
            objects.publish(&grant, winner.id).await,
            Err(StorageError::Conflict)
        );
        assert_eq!(
            objects
                .reserve(&grant, request(case.destination, b""))
                .await,
            Ok(WriteStatus::Reserved)
        );
        assert_eq!(
            objects
                .reserve(&grant, request(case.destination, b""))
                .await,
            Err(StorageError::Capacity)
        );
    })
    .await;
}

#[tokio::test]
async fn a_released_source_is_not_reclaimable_while_a_transfer_is_outstanding() {
    on_both_engines(async |fixture| {
        let registry = fixture.connect().await;
        let case = setup(&registry).await;
        let copy = case.transfer;
        let release = release(copy.reference);
        let target = ReclaimTarget {
            lineage: registry.installation().await.unwrap().lineage,
            owner: case.owner,
            location: case.original.location,
            write: case.original.id,
            release,
        };
        let registry =
            registry.with_reclaim_coordinator(Box::new(Coordinator(Arc::new(Mutex::new(target)))));
        let (grant, access) = bind_owner(case.owner);
        let objects = registry.objects(access);
        objects
            .reserve_transfer(&grant, copy, UNIX_EPOCH + AGE)
            .await
            .unwrap();
        objects.release(&grant, release).await.unwrap();
        assert_eq!(
            objects.copy_transfer(&grant, copy).await,
            Err(StorageError::Missing)
        );
        assert_eq!(
            objects.reclaim_local(&grant, release).await,
            Err(StorageError::Uncertain)
        );
        let files = candidates(fixture.path(ROOT));
        assert_eq!(files.len(), 1);
        assert_eq!(fs::read(&files[0]).unwrap(), BYTES);
        assert!(candidates(fixture.path(OTHER)).is_empty());
    })
    .await;
}

#[tokio::test]
async fn a_blocked_destination_can_be_retried_without_an_extra_reservation() {
    on_both_engines(async |fixture| {
        let registry = single_slot(&fixture).await;
        let case = setup(&registry).await;
        let copy = case.transfer;
        let (grant, access) = bind_owner(case.owner);
        let objects = registry.objects(access);
        let full = request(case.destination, b"");
        objects.reserve(&grant, full).await.unwrap();
        let reserve = || objects.reserve_transfer(&grant, copy, UNIX_EPOCH + AGE);
        assert_eq!(reserve().await, Err(StorageError::Capacity));
        assert_eq!(
            objects.transfer_status(&grant, copy).await,
            Err(StorageError::Missing)
        );
        objects.abandon(&grant, full.id).await.unwrap();
        assert_eq!(reserve().await, Ok(Some(TransferStatus::Reserved)));
        let archive = fixture.path(OTHER);
        let parked = archive.with_extension("offline");
        fs::rename(archive, &parked).unwrap();
        assert_eq!(
            objects.copy_transfer(&grant, copy).await,
            Err(StorageError::Unavailable)
        );
        fs::create_dir(archive).unwrap();
        assert_eq!(
            objects.copy_transfer(&grant, copy).await,
            Err(StorageError::WrongRoot)
        );
        assert_eq!(fs::read_dir(archive).unwrap().count(), 0);
        fs::remove_dir(archive).unwrap();
        fs::rename(parked, archive).unwrap();
        assert_eq!(reserve().await, Ok(Some(TransferStatus::Reserved)));
        objects.copy_transfer(&grant, copy).await.unwrap();
        assert_eq!(
            objects.transfer_status(&grant, copy).await,
            Ok(TransferStatus::Verified)
        );
    })
    .await;
}

async fn sqlite(temp: &tempfile::TempDir, pool: &SqlitePool) -> LocalRegistry {
    let base = temp.path().canonicalize().unwrap();
    let roots = [ROOT, OTHER].map(|key| (key.to_owned(), base.join(key)));
    for (_, path) in &roots {
        fs::create_dir_all(path).unwrap();
    }
    LocalRegistry::sqlite(pool.clone(), roots.into())
        .await
        .unwrap()
}

#[tokio::test]
async fn losing_policy_approval_during_admission_rolls_back_the_write_and_charge() {
    let temp = tempfile::tempdir().unwrap();
    let pool = SqlitePool::connect("sqlite::memory:").await.unwrap();
    let registry = sqlite(&temp, &pool)
        .await
        .with_local_quota(OTHER, 4096)
        .unwrap();
    let case = setup(&registry).await;
    let copy = case.transfer;
    let (grant, access) = bind_owner(case.owner);
    let objects = registry.objects(access);
    sqlx::query(
        "create trigger withdraw after insert on storage_writes
         begin delete from storage_policy_assignments; end",
    )
    .execute(&pool)
    .await
    .unwrap();
    let reserve = || objects.reserve_transfer(&grant, copy, UNIX_EPOCH + AGE);
    assert_eq!(reserve().await, Err(StorageError::Conflict));
    assert_eq!(
        objects.transfer_status(&grant, copy).await,
        Err(StorageError::Missing)
    );
    sqlx::query("drop trigger withdraw")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(reserve().await, Ok(Some(TransferStatus::Reserved)));
}

#[tokio::test]
async fn an_unconfirmed_stage_is_not_permission_to_repeat_an_upload() {
    let temp = tempfile::tempdir().unwrap();
    let pool = SqlitePool::connect("sqlite::memory:").await.unwrap();
    let registry = sqlite(&temp, &pool).await;
    let case = setup(&registry).await;
    let copy = case.transfer;
    let (grant, access) = bind_owner(case.owner);
    let objects = registry.objects(access);
    objects
        .reserve_transfer(&grant, copy, UNIX_EPOCH + AGE)
        .await
        .unwrap();
    sqlx::query(
        "create trigger lose_stage before update of state on storage_writes
                 when old.state = 1 and new.state = 2 begin select raise(ignore); end",
    )
    .execute(&pool)
    .await
    .unwrap();
    assert_eq!(
        objects.copy_transfer(&grant, copy).await,
        Err(StorageError::Uncertain)
    );
    sqlx::query("drop trigger lose_stage")
        .execute(&pool)
        .await
        .unwrap();
    drop(registry);
    let registry = sqlite(&temp, &pool).await;
    let (grant, access) = bind_owner(case.owner);
    let objects = registry.objects(access);
    let archive = temp.path().join(OTHER);
    let files = candidates(&archive);
    assert_eq!(files.len(), 1);
    assert_eq!(
        objects.transfer_status(&grant, copy).await,
        Err(StorageError::Uncertain)
    );
    assert_eq!(
        objects.copy_transfer(&grant, copy).await,
        Err(StorageError::Uncertain)
    );
    assert_eq!(candidates(&archive), files);
    assert_eq!(fs::read(&files[0]).unwrap(), BYTES);
}

#[tokio::test]
async fn a_lost_verification_is_retried_against_the_original_staged_bytes() {
    let temp = tempfile::tempdir().unwrap();
    let pool = SqlitePool::connect("sqlite::memory:").await.unwrap();
    let registry = sqlite(&temp, &pool).await;
    let case = setup(&registry).await;
    let copy = case.transfer;
    let (grant, access) = bind_owner(case.owner);
    let objects = registry.objects(access);
    objects
        .reserve_transfer(&grant, copy, UNIX_EPOCH + AGE)
        .await
        .unwrap();
    sqlx::query(
        "create trigger lose_verify before update of state on storage_writes
                 when old.state = 2 and new.state = 3 begin select raise(ignore); end",
    )
    .execute(&pool)
    .await
    .unwrap();
    assert_eq!(
        objects.copy_transfer(&grant, copy).await,
        Err(StorageError::Uncertain)
    );
    sqlx::query("drop trigger lose_verify")
        .execute(&pool)
        .await
        .unwrap();
    let archive = temp.path().join(OTHER);
    let files = candidates(&archive);
    assert_eq!(files.len(), 1);
    assert_eq!(
        objects.transfer_status(&grant, copy).await,
        Ok(TransferStatus::Staged)
    );
    objects.copy_transfer(&grant, copy).await.unwrap();
    assert_eq!(
        objects.transfer_status(&grant, copy).await,
        Ok(TransferStatus::Verified)
    );
    assert_eq!(candidates(&archive), files);
    let corrupt = vec![0xa5; BYTES.len()];
    fs::write(&files[0], &corrupt).unwrap();
    assert_eq!(
        objects.copy_transfer(&grant, copy).await,
        Err(StorageError::Unverified)
    );
    assert_eq!(fs::read(&files[0]).unwrap(), corrupt);
}
