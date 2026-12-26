use prism3d_contracts::storage::objects_v1::{
    ByteStream, Content, LocationId, Operation, OwnerId, WriteRequest,
};
use prism3d_storage::registry::LocalRegistry;
use prism3d_storage::registry::{
    PlacementPolicy, PolicySubject, TierPreview, TierTransition, TierTrigger, TierUnit,
    TransferRequest, TransferStatus,
};
use sha2::{Digest, Sha256};
use tokio::sync::oneshot;

use super::super::common::Fixture;
use super::super::publication::reclaim::Coordinator;
use super::*;

const FIVE_GIB: u64 = 5 * 1024 * 1024 * 1024;
const OPAQUE_BYTES: u64 = 64 * 1024 * 1024 + 1;
const FULL_BUCKET: &[u8] = &[0x35; 8192];

async fn registry(
    fixture: &Fixture,
    bucket: &BucketFixture,
    budget: u64,
) -> (LocalRegistry, LocationId) {
    let registry = fixture
        .connect()
        .await
        .with_s3(bucket.deployment_with_budget(DEPLOYMENT_KEY, &bucket.name, budget));
    let (issuer, audience) = bind_caller_audience();
    let caller = issuer.issue(prism3d_contracts::host::identity_v1::ProfileId::from(
        Uuid::new_v4(),
    ));
    let location = registry
        .admin(&Host(audience))
        .enroll_bucket(&caller, DEPLOYMENT_SLOT, "Dedicated", bucket.credentials())
        .await
        .unwrap();
    (registry, location.id)
}

#[tokio::test]
async fn a_bucket_warning_uses_the_effective_budget_without_a_disk_reading() {
    use prism3d_contracts::storage::warnings_v1::{Threshold, WarningState};
    use prism3d_storage::registry::CapacityEdit::{QuotaBytes, Warning};

    on_both_engines(async |fixture| {
        let bucket = BucketFixture::fresh().await;
        let (registry, id) = registry(&fixture, &bucket, 16_384).await;
        let (issuer, audience) = bind_caller_audience();
        let caller = issuer.issue(ProfileId::from(Uuid::new_v4()));
        let host = Host(audience);
        let admin = registry.admin(&host);
        let start = registry.location(id).await.unwrap();
        let revision = admin
            .edit_capacity(&caller, id, start.revision, QuotaBytes(Some(8192)))
            .await
            .unwrap();
        admin
            .edit_capacity(
                &caller,
                id,
                revision,
                Warning(Threshold::RemainingPercent(50)),
            )
            .await
            .unwrap();
        let (grant, access) = bind_owner(Uuid::new_v4().into());
        let objects = registry.objects(access);
        objects.reserve(&grant, request(id, BYTES)).await.unwrap();
        let settings = admin.capacity_settings(&caller, id).await.unwrap();
        assert_eq!(settings.warning().unwrap().state, WarningState::Low);
        let capacity = settings.capacity.unwrap();
        assert_eq!(capacity.local, None);
        assert_eq!(capacity.deployment_limit_bytes, Some(16_384));
        assert_eq!(capacity.available_bytes(), 4096);
        assert_eq!(
            objects.reserve(&grant, request(id, FULL_BUCKET)).await,
            Err(StorageError::Capacity)
        );
    })
    .await;
}

#[tokio::test]
async fn tiering_preview_checks_bucket_custody_and_budget_without_uploading() {
    use std::time::{Duration, UNIX_EPOCH};

    on_both_engines(async |fixture| {
        let bucket = BucketFixture::fresh().await;
        let (registry, destination) = registry(&fixture, &bucket, TEST_BUDGET).await;
        let source = registry
            .register(super::super::ROOT, "Local")
            .await
            .unwrap()
            .id;
        let (grant, access) = bind_owner(Uuid::new_v4().into());
        let objects = registry.objects(access);
        let intent = request(source, FULL_BUCKET);
        objects.reserve(&grant, intent).await.unwrap();
        objects
            .stage(&grant, intent.id, &mut Slice(FULL_BUCKET))
            .await
            .unwrap();
        objects.verify(&grant, intent.id).await.unwrap();
        let reference = objects.publish(&grant, intent.id).await.unwrap();
        let policy = PlacementPolicy {
            initial: source,
            transition: Some(TierTransition {
                destination,
                trigger: TierTrigger::Age(Duration::ZERO),
            }),
        };
        let unit = TierUnit::Finalized {
            reference,
            finalized_at: UNIX_EPOCH,
        };
        let preview = || objects.preview_tiering(&grant, policy, unit, UNIX_EPOCH);
        assert_eq!(
            preview().await,
            Ok(TierPreview::WouldMove {
                destination,
                versions: 1,
                charge_bytes: TEST_BUDGET
            })
        );
        bucket.custody.0.store(true, Ordering::Release);
        assert_eq!(
            preview().await,
            Ok(TierPreview::Blocked {
                location: destination,
                reason: StorageError::Uncertain
            })
        );
        bucket.custody.0.store(false, Ordering::Release);
        objects
            .reserve(&grant, request(destination, b""))
            .await
            .unwrap();
        assert_eq!(
            preview().await,
            Ok(TierPreview::Blocked {
                location: destination,
                reason: StorageError::Capacity
            })
        );
        let listed = bucket
            .control
            .list_objects_v2()
            .bucket(&bucket.name)
            .prefix("objects/")
            .send()
            .await
            .unwrap();
        assert!(listed.contents().is_empty());
    })
    .await;
}

async fn bucket_copy(fixture: &Fixture, bucket: &BucketFixture) -> (OwnerId, TransferRequest) {
    use std::time::{Duration, UNIX_EPOCH};

    let (registry, destination) = registry(fixture, bucket, TEST_BUDGET).await;
    let source = registry
        .register(super::super::ROOT, "Local")
        .await
        .unwrap()
        .id;
    let (issuer, audience) = bind_caller_audience();
    let caller = issuer.issue(ProfileId::from(Uuid::new_v4()));
    let policy = PlacementPolicy {
        initial: source,
        transition: Some(TierTransition {
            destination,
            trigger: TierTrigger::Age(Duration::ZERO),
        }),
    };
    let saved = registry
        .admin(&Host(audience))
        .save_policy(&caller, None, "Cold", policy)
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
    let write = request(source, FULL_BUCKET);
    objects.reserve(&grant, write).await.unwrap();
    objects
        .stage(&grant, write.id, &mut Slice(FULL_BUCKET))
        .await
        .unwrap();
    objects.verify(&grant, write.id).await.unwrap();
    let reference = objects.publish(&grant, write.id).await.unwrap();
    let copy = TransferRequest {
        id: Uuid::new_v4().into(),
        assignment,
        reference,
        finalized_at: UNIX_EPOCH,
    };
    objects
        .reserve_transfer(&grant, copy, UNIX_EPOCH)
        .await
        .unwrap();
    objects.copy_transfer(&grant, copy).await.unwrap();
    assert_eq!(
        objects.transfer_status(&grant, copy).await,
        Ok(TransferStatus::Verified)
    );
    (owner, copy)
}

#[tokio::test]
async fn snapshot_reads_the_exact_bucket_copy_and_rejects_corruption_or_lost_custody() {
    use super::super::publication::snapshots::{Handoff, contents};
    use prism3d_contracts::snapshots_v1::SnapshotError;

    on_both_engines(async |fixture| {
        let bucket = BucketFixture::fresh().await;
        let (owner, copy) = bucket_copy(&fixture, &bucket).await;
        let connect = async || {
            Arc::new(
                fixture
                    .connect()
                    .await
                    .with_s3(bucket.deployment(DEPLOYMENT_KEY, &bucket.name)),
            )
        };
        let registry = connect().await;
        let (grant, access) = bind_owner(owner);
        let objects = registry.objects(access);
        objects.switch_transfer(&grant, copy).await.unwrap();
        let host = Handoff::start(&registry).await;
        let saved = host.pin(owner, &[copy.reference]).await.unwrap();
        let pin = saved.objects[0];
        objects
            .release(
                &grant,
                ReleaseRequest {
                    id: Uuid::new_v4().into(),
                    reference: copy.reference,
                },
            )
            .await
            .unwrap();
        drop(registry);
        let host = host.restart(&connect().await);
        let mut stream = host.open(pin).await.unwrap();
        let key = bucket.object_key().await;
        bucket.mutate(&key, &[0x71; 8192]).await;
        assert_eq!(
            host.open(pin).await.err(),
            Some(SnapshotError::Storage(StorageError::Unverified))
        );
        assert_eq!(contents(&mut *stream).await, FULL_BUCKET);
        bucket.mutate(&key, FULL_BUCKET).await;
        bucket.custody.0.store(true, Ordering::Release);
        assert_eq!(
            host.open(pin).await.err(),
            Some(SnapshotError::Storage(StorageError::Uncertain))
        );
        bucket.custody.0.store(false, Ordering::Release);
        assert_eq!(host.pin(owner, &[copy.reference]).await, Ok(saved));
        host.release().await.unwrap();
        assert_eq!(bucket.object_key().await, key);
    })
    .await;
}

#[tokio::test]
async fn transfer_verification_reopens_the_same_bucket_candidate_after_restart() {
    on_both_engines(async |fixture| {
        let bucket = BucketFixture::fresh().await;
        let (owner, copy) = bucket_copy(&fixture, &bucket).await;
        let reference = copy.reference;
        let key = bucket.object_key().await;

        let restarted = fixture
            .connect()
            .await
            .with_s3(bucket.deployment(DEPLOYMENT_KEY, &bucket.name));
        let (grant, access) = bind_owner(owner);
        let objects = restarted.objects(access);
        bucket.mutate(&key, &[0x36; 8192]).await;
        assert_eq!(
            objects.copy_transfer(&grant, copy).await,
            Err(StorageError::Unverified)
        );
        assert_eq!(
            objects.switch_transfer(&grant, copy).await,
            Err(StorageError::Unverified)
        );
        assert_eq!(bucket.object_key().await, key);
        let range = ByteRange {
            offset: 0,
            length: 1,
        };
        let mut reader = objects.open_range(&grant, reference, range).await.unwrap();
        let mut byte = [0];
        assert_eq!(reader.read(&mut byte).await.unwrap(), 1);
        assert_eq!(byte, [0x35]);
    })
    .await;
}

#[tokio::test]
async fn acceptance_worker_refuses_corrupt_bucket_bytes_and_resumes_without_another_upload() {
    use prism3d_storage::registry::{TierOutcome, TierStep};

    use super::super::publication::{drain, run_once};

    on_both_engines(async |fixture| {
        let bucket = BucketFixture::fresh().await;
        let (owner, copy) = bucket_copy(&fixture, &bucket).await;
        let key = bucket.object_key().await;
        bucket.mutate(&key, &[0x36; 8192]).await;
        let registry = fixture
            .connect()
            .await
            .with_s3(bucket.deployment(DEPLOYMENT_KEY, &bucket.name));
        let (grant, access) = bind_owner(owner);
        let objects = registry.objects(access);
        assert_eq!(
            run_once(&objects, &grant, copy).await,
            TierOutcome::Blocked {
                step: TierStep::Switch,
                reason: StorageError::Unverified,
            }
        );
        let range = ByteRange {
            offset: 0,
            length: 8192,
        };
        let mut prior = objects
            .open_range(&grant, copy.reference, range)
            .await
            .unwrap();
        // Repair the fixture externally, then disallow all candidate uploads.
        // A retry must verify the existing object, not repopulate the bucket.
        bucket.mutate(&key, FULL_BUCKET).await;
        bucket.deny_candidate_uploads().await;
        assert_eq!(
            run_once(&objects, &grant, copy).await,
            TierOutcome::Switched
        );
        assert_eq!(drain(&mut *prior).await, FULL_BUCKET);
        drop((prior, registry));

        let registry = fixture
            .connect()
            .await
            .with_s3(bucket.deployment(DEPLOYMENT_KEY, &bucket.name));
        let (grant, access) = bind_owner(owner);
        let objects = registry.objects(access);
        let mut current = objects
            .open_range(&grant, copy.reference, range)
            .await
            .unwrap();
        assert_eq!(drain(&mut *current).await, FULL_BUCKET);
        assert_eq!(bucket.object_key().await, key);
        bucket.custody.0.store(true, Ordering::Release);
        assert_eq!(
            objects
                .open_range(&grant, copy.reference, range)
                .await
                .err(),
            Some(StorageError::Uncertain)
        );
    })
    .await;
}

#[tokio::test]
async fn switch_to_a_bucket_keeps_the_link_but_never_substitutes_the_local_copy() {
    on_both_engines(async |fixture| {
        let bucket = BucketFixture::fresh().await;
        let (owner, copy) = bucket_copy(&fixture, &bucket).await;
        let registry = fixture
            .connect()
            .await
            .with_s3(bucket.deployment(DEPLOYMENT_KEY, &bucket.name));
        let (grant, access) = bind_owner(owner);
        let objects = registry.objects(access);
        objects.switch_transfer(&grant, copy).await.unwrap();
        let range = ByteRange {
            offset: 8191,
            length: 1,
        };
        let mut reader = objects
            .open_range(&grant, copy.reference, range)
            .await
            .unwrap();
        bucket.custody.0.store(true, Ordering::Release);
        assert_eq!(
            objects
                .open_range(&grant, copy.reference, range)
                .await
                .err(),
            Some(StorageError::Uncertain)
        );
        let mut byte = [0];
        assert_eq!(reader.read(&mut byte).await.unwrap(), 1);
        assert_eq!(byte, [0x35]);
        assert_eq!(
            objects.transfer_status(&grant, copy).await,
            Ok(TransferStatus::Switched)
        );
    })
    .await;
}

#[tokio::test]
async fn owners_competing_for_the_last_bucket_space_keep_one_reservation_across_restart() {
    on_both_engines(async |fixture| {
        let bucket = BucketFixture::fresh().await;
        let (first, location) = registry(&fixture, &bucket, TEST_BUDGET).await;
        let second = fixture
            .connect()
            .await
            .with_s3(bucket.deployment(DEPLOYMENT_KEY, &bucket.name));
        let left = Uuid::new_v4().into();
        let right = Uuid::new_v4().into();
        let (a, access) = bind_owner(left);
        let (b, other_access) = bind_owner(right);
        // Identical write IDs in different owner namespaces are not retries.
        let intent = request(location, FULL_BUCKET);
        let one = first.objects(access);
        let two = second.objects(other_access);
        let (winner, loser) = match tokio::join!(one.reserve(&a, intent), two.reserve(&b, intent)) {
            (Ok(WriteStatus::Reserved), Err(StorageError::Capacity)) => (left, right),
            (Err(StorageError::Capacity), Ok(WriteStatus::Reserved)) => (right, left),
            results => panic!("expected exactly one owner to fit: {results:?}"),
        };
        drop((first, second));

        let restarted = fixture
            .connect()
            .await
            .with_s3(bucket.deployment(DEPLOYMENT_KEY, &bucket.name));
        let (grant, access) = bind_owner(winner);
        let objects = restarted.objects(access);
        assert_eq!(
            objects.reserve(&grant, intent).await,
            Ok(WriteStatus::Reserved)
        );
        let (other, access) = bind_owner(loser);
        let peer = restarted.objects(access);
        assert_eq!(
            peer.write_status(&other, intent.id).await,
            Err(StorageError::Missing)
        );
        assert_eq!(
            peer.reserve(&other, intent).await,
            Err(StorageError::Capacity)
        );
    })
    .await;
}

#[tokio::test]
async fn release_retries_do_not_refund_bucket_space_while_a_reader_is_open() {
    on_both_engines(async |fixture| {
        let bucket = BucketFixture::fresh().await;
        let (registry, location) = registry(&fixture, &bucket, TEST_BUDGET).await;
        let owner = Uuid::new_v4().into();
        let (grant, access) = bind_owner(owner);
        let objects = registry.objects(access);
        let intent = request(location, FULL_BUCKET);
        objects.reserve(&grant, intent).await.unwrap();
        objects
            .stage(&grant, intent.id, &mut Slice(FULL_BUCKET))
            .await
            .unwrap();
        objects.verify(&grant, intent.id).await.unwrap();
        let reference = objects.publish(&grant, intent.id).await.unwrap();
        let range = ByteRange {
            offset: TEST_BUDGET - 1,
            length: 1,
        };
        let mut reader = objects.open_range(&grant, reference, range).await.unwrap();
        let (issuer, audience) = bind_caller_audience();
        let caller = issuer.issue(ProfileId::from(Uuid::new_v4()));
        let host = Host(audience);
        let admin = registry.admin(&host);
        let release = ReleaseRequest {
            id: Uuid::new_v4().into(),
            reference,
        };
        let (other, access) = bind_owner(Uuid::new_v4().into());
        let peer = registry.objects(access);
        let next = request(location, BYTES);
        for _ in 0..2 {
            objects.release(&grant, release).await.unwrap();
            let report = admin.capacity(&caller, location).await.unwrap();
            assert_eq!(report.quota_bytes, Some(TEST_BUDGET));
            assert_eq!(report.charged_bytes, TEST_BUDGET);
            assert_eq!(report.pending_bytes, 0);
            assert_eq!(report.local, None);
            assert_eq!(report.available_bytes(), 0);
            assert_eq!(
                peer.reserve(&other, next).await,
                Err(StorageError::Capacity)
            );
        }
        let mut byte = [0];
        assert_eq!(reader.read(&mut byte).await.unwrap(), 1);
        assert_eq!(byte, [0x35]);
        drop(reader);
        let target = prism3d_storage::registry::ReclaimTarget {
            lineage: registry.installation().await.unwrap().lineage,
            owner,
            location,
            write: intent.id,
            release,
        };
        let coordinator = Coordinator(Arc::new(tokio::sync::Mutex::new(target)));
        let registry = registry.with_reclaim_coordinator(Box::new(coordinator));
        let (grant, access) = bind_owner(owner);
        let objects = registry.objects(access);
        assert_eq!(
            objects.reclaim_local(&grant, release).await,
            Err(StorageError::Uncertain)
        );
        assert_eq!(
            objects.reserve(&grant, next).await,
            Err(StorageError::Capacity)
        );
    })
    .await;
}

#[tokio::test]
async fn a_discarded_upload_keeps_its_budget_until_the_owner_abandons_it() {
    on_both_engines(async |fixture| {
        let bucket = BucketFixture::fresh().await;
        let (registry, location) = registry(&fixture, &bucket, TEST_BUDGET).await;
        let (grant, access) = bind_owner(Uuid::new_v4().into());
        let objects = registry.objects(access);
        let intent = request(location, FULL_BUCKET);
        objects.reserve(&grant, intent).await.unwrap();
        assert_eq!(
            objects.stage(&grant, intent.id, &mut Slice(b"short")).await,
            Err(StorageError::Unverified)
        );
        let (peer, access) = bind_owner(Uuid::new_v4().into());
        let other = registry.objects(access);
        let next = request(location, FULL_BUCKET);
        assert_eq!(
            other.reserve(&peer, next).await,
            Err(StorageError::Capacity)
        );
        objects.abandon(&grant, intent.id).await.unwrap();
        assert_eq!(other.reserve(&peer, next).await, Ok(WriteStatus::Reserved));
        objects.abandon(&grant, intent.id).await.unwrap();
        assert_eq!(
            objects.reserve(&grant, request(location, BYTES)).await,
            Err(StorageError::Capacity)
        );
    })
    .await;
}

#[tokio::test]
async fn abandonment_cannot_refund_bucket_space_while_an_upload_can_still_finish() {
    on_both_engines(async |fixture| {
        let bucket = BucketFixture::fresh().await;
        let (registry, location) = registry(&fixture, &bucket, TEST_BUDGET).await;
        let (grant, access) = bind_owner(Uuid::new_v4().into());
        let objects = registry.objects(access);
        let intent = request(location, FULL_BUCKET);
        objects.reserve(&grant, intent).await.unwrap();
        let (entered, ready) = oneshot::channel();
        let (resume, until) = oneshot::channel();
        let mut source = Paused {
            bytes: Slice(FULL_BUCKET),
            pause: Some(Pause(entered, until)),
        };
        let abandon = async {
            // Staging has all the bytes but is still waiting for EOF before PUT.
            ready.await.unwrap();
            objects.abandon(&grant, intent.id).await.unwrap();
            let (other, access) = bind_owner(Uuid::new_v4().into());
            let peer = registry.objects(access);
            assert_eq!(
                peer.reserve(&other, request(location, BYTES)).await,
                Err(StorageError::Capacity)
            );
            resume.send(Ok(())).unwrap();
        };
        let (stage, ()) = tokio::join!(objects.stage(&grant, intent.id, &mut source), abandon);
        assert_eq!(stage, Err(StorageError::Uncertain));
        assert_eq!(
            objects.write_status(&grant, intent.id).await,
            Ok(WriteStatus::Abandoned)
        );
        // The late PUT succeeded: the bytes are no longer pending, but
        // abandonment cannot free the bucket quota or resurrect the write.
        let (issuer, audience) = bind_caller_audience();
        let caller = issuer.issue(ProfileId::from(Uuid::new_v4()));
        let report = registry
            .admin(&Host(audience))
            .capacity(&caller, location)
            .await
            .unwrap();
        assert_eq!((report.charged_bytes, report.pending_bytes), (8192, 0));
        assert_eq!(
            objects.publish(&grant, intent.id).await,
            Err(StorageError::Conflict)
        );
    })
    .await;
}

#[tokio::test]
async fn single_put_limit_is_independent_of_the_bucket_budget_and_leaves_no_charge() {
    on_both_engines(async |fixture| {
        let bucket = BucketFixture::fresh().await;
        let (registry, location) = registry(&fixture, &bucket, FIVE_GIB + 1).await;
        let (grant, access) = bind_owner(Uuid::new_v4().into());
        let objects = registry.objects(access);
        let mut large = request(location, b"");
        large.content.bytes = FIVE_GIB + 1;
        assert_eq!(
            objects.reserve(&grant, large).await,
            Err(StorageError::Capacity)
        );
        assert_eq!(
            objects.write_status(&grant, large.id).await,
            Err(StorageError::Missing)
        );

        // The exact boundary needs no scratch on reserve; an attempted stage
        // would still require allocating space on the actual scratch volume.
        large.content.bytes = FIVE_GIB;
        assert_eq!(
            objects.reserve(&grant, large).await,
            Ok(WriteStatus::Reserved)
        );
    })
    .await;
}

struct Opaque(u64);

impl ByteStream for Opaque {
    fn read<'a>(&'a mut self, output: &'a mut [u8]) -> Operation<'a, usize> {
        Box::pin(async move {
            let count = usize::try_from(self.0).unwrap().min(output.len());
            output[..count].fill(0x91);
            if count != 0 && count as u64 == self.0 {
                output[count - 1] = 0xff;
            }
            self.0 -= count as u64;
            Ok(count)
        })
    }
}

fn opaque_digest() -> [u8; 32] {
    let mut hash = Sha256::new();
    let block = [0x91; 64 * 1024];
    for _ in 0..1024 {
        hash.update(block);
    }
    hash.update([0xff]);
    hash.finalize().into()
}

async fn assert_opaque(reader: &mut dyn ByteStream) {
    let mut buffer = vec![0; 64 * 1024];
    let mut remaining = OPAQUE_BYTES;
    while remaining > 0 {
        let count = reader.read(&mut buffer).await.unwrap();
        assert!(count > 0);
        remaining -= count as u64;
        let expected = if remaining == 0 { 0xff } else { 0x91 };
        assert!(buffer[..count - 1].iter().all(|&byte| byte == 0x91));
        assert_eq!(buffer[count - 1], expected);
    }
    assert_eq!(reader.read(&mut buffer).await.unwrap(), 0);
}

#[tokio::test]
async fn opaque_payload_above_the_old_cap_is_published_and_read_back_exactly() {
    on_both_engines(async |fixture| {
        let bucket = BucketFixture::fresh().await;
        let (registry, location) = registry(&fixture, &bucket, FIVE_GIB + 1).await;
        let (grant, access) = bind_owner(Uuid::new_v4().into());
        let objects = registry.objects(access);
        let write = WriteRequest {
            content: Content {
                bytes: OPAQUE_BYTES,
                sha256: opaque_digest(),
            },
            ..request(location, b"")
        };
        objects.reserve(&grant, write).await.unwrap();
        objects
            .stage(&grant, write.id, &mut Opaque(OPAQUE_BYTES))
            .await
            .unwrap();
        objects.verify(&grant, write.id).await.unwrap();
        let reference = objects.publish(&grant, write.id).await.unwrap();
        assert_eq!(reference.content, write.content);
        let range = ByteRange {
            offset: 0,
            length: OPAQUE_BYTES,
        };
        let mut reader = objects.open_range(&grant, reference, range).await.unwrap();
        assert_opaque(reader.as_mut()).await;
    })
    .await;
}
