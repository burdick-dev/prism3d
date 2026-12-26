use std::fs;
use std::path::Path;

use prism3d_contracts::storage::objects_v1::{
    ByteRange, ByteStream, ObjectRef, OwnerGrant, ReleaseRequest, StorageError, WriteRequest,
    WriteStatus, bind_owner,
};
use prism3d_storage::registry::{LocalObjects, LocalRegistry};
use uuid::Uuid;

use super::{BYTES, OTHER, ROOT, Slice, candidates, on_both_engines, request};

#[path = "publication/reclaim.rs"]
pub(super) mod reclaim;
#[path = "publication/snapshots.rs"]
pub(super) mod snapshots;
#[path = "publication/tiering.rs"]
mod tiering;
#[path = "publication/transfer.rs"]
mod transfer;
pub(super) use transfer::worker::run_once;

struct PublishedFixture {
    request: WriteRequest,
    reference: ObjectRef,
}

async fn published(
    objects: &LocalObjects<&LocalRegistry>,
    grant: &OwnerGrant,
    request: WriteRequest,
    bytes: &[u8],
) -> PublishedFixture {
    objects.reserve(grant, request).await.unwrap();
    objects
        .stage(grant, request.id, &mut Slice(bytes))
        .await
        .unwrap();
    objects.verify(grant, request.id).await.unwrap();
    PublishedFixture {
        request,
        reference: objects.publish(grant, request.id).await.unwrap(),
    }
}

fn guessed_reference(file: &Path, request: WriteRequest) -> ObjectRef {
    let leaf = file.file_name().unwrap().to_str().unwrap();
    let object = Uuid::parse_str(leaf.strip_prefix(".prism3d-stage-").unwrap()).unwrap();
    ObjectRef {
        object: object.into(),
        content: request.content,
    }
}

fn release(reference: ObjectRef) -> ReleaseRequest {
    ReleaseRequest {
        id: Uuid::new_v4().into(),
        reference,
    }
}

const fn range(offset: u64, length: u64) -> ByteRange {
    ByteRange { offset, length }
}

pub(super) async fn drain(reader: &mut dyn ByteStream) -> Vec<u8> {
    let mut all = Vec::new();
    let mut chunk = [0; 8192];
    loop {
        let count = reader.read(&mut chunk).await.unwrap();
        if count == 0 {
            return all;
        }
        all.extend_from_slice(&chunk[..count]);
    }
}

async fn rejects_open(
    objects: &LocalObjects<&LocalRegistry>,
    grant: &OwnerGrant,
    reference: ObjectRef,
    interval: ByteRange,
    error: StorageError,
) {
    assert_eq!(
        objects.open_range(grant, reference, interval).await.err(),
        Some(error)
    );
}

#[tokio::test]
async fn released_local_bytes_stay_locked_until_the_last_reader_finishes() {
    on_both_engines(async |fixture| {
        let registry = fixture.connect().await;
        let location = registry.register(ROOT, "Local").await.unwrap().id;
        let owner = Uuid::new_v4().into();
        let (grant, access) = bind_owner(owner);
        let objects = registry.objects(access);
        let original = published(&objects, &grant, request(location, BYTES), BYTES).await;
        let file = candidates(fixture.path(ROOT)).pop().unwrap();
        let exclusive = fs::File::open(file).unwrap();

        let peer = fixture.connect().await;
        let (peer_grant, peer_access) = bind_owner(owner);
        let other = peer.objects(peer_access);
        let reference = original.reference;
        let empty = objects
            .open_range(&grant, reference, range(0, 0))
            .await
            .unwrap();
        let mut reader = other
            .open_range(&peer_grant, reference, range(2, 5))
            .await
            .unwrap();
        objects.release(&grant, release(reference)).await.unwrap();
        assert!(matches!(
            exclusive.try_lock(),
            Err(fs::TryLockError::WouldBlock)
        ));
        drop(empty);
        assert!(matches!(
            exclusive.try_lock(),
            Err(fs::TryLockError::WouldBlock)
        ));
        assert_eq!(drain(&mut *reader).await, &BYTES[2..7]);
        drop(reader);
        exclusive.try_lock().unwrap();
        rejects_open(
            &objects,
            &grant,
            reference,
            range(0, 1),
            StorageError::Missing,
        )
        .await;
    })
    .await;
}

#[tokio::test]
async fn exclusive_local_access_blocks_verification_publication_and_new_readers_until_retry() {
    on_both_engines(async |fixture| {
        let registry = fixture.connect().await;
        let location = registry.register(ROOT, "Local").await.unwrap().id;
        let (grant, access) = bind_owner(Uuid::new_v4().into());
        let objects = registry.objects(access);
        let intent = request(location, BYTES);
        objects.reserve(&grant, intent).await.unwrap();
        objects
            .stage(&grant, intent.id, &mut Slice(BYTES))
            .await
            .unwrap();
        let file = candidates(fixture.path(ROOT)).pop().unwrap();
        let exclusive = fs::File::open(file).unwrap();

        exclusive.try_lock().unwrap();
        assert_eq!(
            objects.verify(&grant, intent.id).await,
            Err(StorageError::Unavailable)
        );
        exclusive.unlock().unwrap();
        objects.verify(&grant, intent.id).await.unwrap();

        exclusive.try_lock().unwrap();
        assert_eq!(
            objects.publish(&grant, intent.id).await,
            Err(StorageError::Unavailable)
        );
        assert_eq!(
            objects.write_status(&grant, intent.id).await,
            Ok(WriteStatus::Verified)
        );
        exclusive.unlock().unwrap();
        let reference = objects.publish(&grant, intent.id).await.unwrap();

        exclusive.try_lock().unwrap();
        rejects_open(
            &objects,
            &grant,
            reference,
            range(0, 0),
            StorageError::Unavailable,
        )
        .await;
        exclusive.unlock().unwrap();
        let mut reader = objects
            .open_range(&grant, reference, range(0, 3))
            .await
            .unwrap();
        assert_eq!(drain(&mut *reader).await, &BYTES[..3]);
    })
    .await;
}

#[tokio::test]
async fn first_publication_requires_a_readable_candidate_and_never_retargets_it() {
    on_both_engines(async |fixture| {
        let registry = fixture.connect().await;
        let location = registry.register(ROOT, "Local").await.unwrap().id;
        registry.register(OTHER, "Other").await.unwrap();
        let (grant, access) = bind_owner(Uuid::new_v4().into());
        let objects = registry.objects(access);
        let intent = request(location, BYTES);
        objects.reserve(&grant, intent).await.unwrap();
        assert_eq!(
            objects.publish(&grant, intent.id).await,
            Err(StorageError::Conflict)
        );
        objects
            .stage(&grant, intent.id, &mut Slice(BYTES))
            .await
            .unwrap();
        assert_eq!(
            objects.publish(&grant, intent.id).await,
            Err(StorageError::Conflict)
        );
        objects.verify(&grant, intent.id).await.unwrap();
        let root = fixture.path(ROOT);
        let guess = guessed_reference(&candidates(root)[0], intent);
        rejects_open(&objects, &grant, guess, range(0, 0), StorageError::Missing).await;
        assert_eq!(
            objects.release(&grant, release(guess)).await,
            Err(StorageError::Missing)
        );
        let moved = root.with_extension("offline");
        fs::rename(root, &moved).unwrap();
        assert_eq!(
            objects.publish(&grant, intent.id).await,
            Err(StorageError::Unavailable)
        );
        fs::create_dir(root).unwrap();
        assert_eq!(
            objects.publish(&grant, intent.id).await,
            Err(StorageError::WrongRoot)
        );
        assert_eq!(root.read_dir().unwrap().count(), 0);
        assert!(candidates(fixture.path(OTHER)).is_empty());
        assert_eq!(
            objects.write_status(&grant, intent.id).await.unwrap(),
            WriteStatus::Verified
        );

        fs::remove_dir(root).unwrap();
        fs::rename(moved, root).unwrap();
        let reference = objects.publish(&grant, intent.id).await.unwrap();
        assert_eq!(reference, guess);
        let mut reader = objects
            .open_range(&grant, reference, range(0, intent.content.bytes))
            .await
            .unwrap();
        assert_eq!(drain(&mut *reader).await, BYTES);
    })
    .await;
}

#[tokio::test]
async fn a_verified_candidate_that_was_replaced_cannot_publish() {
    on_both_engines(async |fixture| {
        let registry = fixture.connect().await;
        let location = registry.register(ROOT, "Local").await.unwrap().id;
        let (grant, access) = bind_owner(Uuid::new_v4().into());
        let objects = registry.objects(access);
        let intent = request(location, BYTES);
        objects.reserve(&grant, intent).await.unwrap();
        objects
            .stage(&grant, intent.id, &mut Slice(BYTES))
            .await
            .unwrap();
        objects.verify(&grant, intent.id).await.unwrap();
        let path = candidates(fixture.path(ROOT)).pop().unwrap();
        fs::rename(&path, fixture.path(OTHER).join("original")).unwrap();
        let reference = guessed_reference(&path, intent);
        assert_eq!(
            objects.publish(&grant, intent.id).await,
            Err(StorageError::Uncertain)
        );
        fs::write(&path, b"short").unwrap();
        assert_eq!(
            objects.publish(&grant, intent.id).await,
            Err(StorageError::Unverified)
        );
        fs::write(&path, BYTES).unwrap();
        assert_eq!(
            objects.publish(&grant, intent.id).await,
            Err(StorageError::Uncertain)
        );
        rejects_open(
            &objects,
            &grant,
            reference,
            range(0, 0),
            StorageError::Missing,
        )
        .await;
    })
    .await;
}

#[tokio::test]
async fn concurrent_publication_and_lost_reply_recover_one_historical_receipt() {
    on_both_engines(async |fixture| {
        let registry = fixture.connect().await;
        let second = fixture.connect().await;
        let location = registry.register(ROOT, "Local").await.unwrap().id;
        let owner = Uuid::new_v4().into();
        let (grant, access) = bind_owner(owner);
        let (another, second_access) = bind_owner(owner);
        let objects = registry.objects(access);
        let peer = second.objects(second_access);
        let intent = request(location, BYTES);
        objects.reserve(&grant, intent).await.unwrap();
        objects
            .stage(&grant, intent.id, &mut Slice(BYTES))
            .await
            .unwrap();
        objects.verify(&grant, intent.id).await.unwrap();
        let (first, second) = tokio::join!(
            objects.publish(&grant, intent.id),
            peer.publish(&another, intent.id)
        );
        let expected = first.unwrap();
        assert_eq!(second.unwrap(), expected);
        assert_eq!(candidates(fixture.path(ROOT)).len(), 1);
        drop(registry);

        let root = fixture.path(ROOT);
        let offline = root.with_extension("offline");
        fs::rename(root, offline).unwrap();
        let restarted = fixture.connect().await;
        let (fresh, access) = bind_owner(owner);
        let objects = restarted.objects(access);
        assert_eq!(objects.publish(&fresh, intent.id).await.unwrap(), expected);
        assert_eq!(
            objects.reserve(&fresh, intent).await.unwrap(),
            WriteStatus::Published(expected)
        );
        assert_eq!(
            objects.write_status(&fresh, intent.id).await.unwrap(),
            WriteStatus::Published(expected)
        );
        rejects_open(
            &objects,
            &fresh,
            expected,
            range(0, 0),
            StorageError::Unavailable,
        )
        .await;
    })
    .await;
}

#[tokio::test]
async fn open_scopes_the_exact_live_ref_before_validating_its_range_or_root() {
    on_both_engines(async |fixture| {
        let registry = fixture.connect().await;
        let location = registry.register(ROOT, "Local").await.unwrap().id;
        let owner = Uuid::new_v4().into();
        let (grant, access) = bind_owner(owner);
        let (reminted, _) = bind_owner(owner);
        let (foreign, other_access) = bind_owner(Uuid::new_v4().into());
        let objects = registry.objects(access);
        let other = registry.objects(other_access);
        let intent = request(location, BYTES);
        let reference = published(&objects, &grant, intent, BYTES).await.reference;
        let other_reference = published(&other, &foreign, intent, BYTES).await.reference;
        assert_ne!(reference.object, other_reference.object);
        let root = fixture.path(ROOT);
        fs::rename(root, root.with_extension("offline")).unwrap();
        let invalid = range(u64::MAX, 1);
        for wrong in [&foreign, &reminted] {
            assert_eq!(
                objects.publish(wrong, intent.id).await,
                Err(StorageError::Forbidden)
            );
            rejects_open(&objects, wrong, reference, invalid, StorageError::Forbidden).await;
            assert_eq!(
                objects.release(wrong, release(reference)).await,
                Err(StorageError::Forbidden)
            );
        }
        rejects_open(&other, &foreign, reference, invalid, StorageError::Missing).await;
        assert_eq!(
            other.release(&foreign, release(reference)).await,
            Err(StorageError::Missing)
        );

        let mut wrong = reference;
        wrong.content.sha256[0] ^= 1;
        rejects_open(&objects, &grant, wrong, invalid, StorageError::Conflict).await;
        assert_eq!(
            objects.release(&grant, release(wrong)).await,
            Err(StorageError::Conflict)
        );
        rejects_open(
            &objects,
            &grant,
            reference,
            invalid,
            StorageError::InvalidRange,
        )
        .await;
    })
    .await;
}

#[tokio::test]
async fn ranges_return_only_exact_bytes_and_do_not_accept_truncation_after_open() {
    on_both_engines(async |fixture| {
        let registry = fixture.connect().await;
        let location = registry.register(ROOT, "Local").await.unwrap().id;
        let (grant, access) = bind_owner(Uuid::new_v4().into());
        let objects = registry.objects(access);
        let payload: Vec<u8> = (0_u8..=255).cycle().take(73_321).collect();
        let intent = request(location, &payload);
        let reference = published(&objects, &grant, intent, &payload)
            .await
            .reference;
        let size = reference.content.bytes;
        for (interval, expected) in [
            (range(31, 32_010), &payload[31..32_041]),
            (range(size, 0), b""),
            (range(0, size), payload.as_slice()),
        ] {
            let mut reader = objects
                .open_range(&grant, reference, interval)
                .await
                .unwrap();
            assert_eq!(drain(&mut *reader).await, expected);
        }
        rejects_open(
            &objects,
            &grant,
            reference,
            range(size + 1, 0),
            StorageError::InvalidRange,
        )
        .await;
        let mut reader = objects
            .open_range(&grant, reference, range(size - 1, 1))
            .await
            .unwrap();
        let leaf = candidates(fixture.path(ROOT)).pop().unwrap();
        fs::write(leaf, b"truncated").unwrap();
        assert_eq!(reader.read(&mut [0]).await, Err(StorageError::Unverified));
        rejects_open(
            &objects,
            &grant,
            reference,
            range(0, 0),
            StorageError::Unverified,
        )
        .await;
    })
    .await;
}

#[tokio::test]
async fn release_preserves_the_open_reader_and_write_receipt_but_prevents_new_reads() {
    on_both_engines(async |fixture| {
        let registry = fixture.connect().await;
        let location = registry.register(ROOT, "Local").await.unwrap().id;
        let owner = Uuid::new_v4().into();
        let (grant, access) = bind_owner(owner);
        let objects = registry.objects(access);
        let original = published(&objects, &grant, request(location, BYTES), BYTES).await;
        let reference = original.reference;
        let mut open = objects
            .open_range(&grant, reference, range(0, reference.content.bytes))
            .await
            .unwrap();
        let root = fixture.path(ROOT);
        let moved = root.with_extension("offline");
        fs::rename(root, &moved).unwrap();
        let receipt = release(reference);
        objects.release(&grant, receipt).await.unwrap();
        rejects_open(
            &objects,
            &grant,
            reference,
            range(0, 0),
            StorageError::Missing,
        )
        .await;
        assert_eq!(drain(&mut *open).await, BYTES);
        assert_eq!(candidates(&moved).len(), 1);

        let restarted = fixture.connect().await;
        let (fresh, access) = bind_owner(owner);
        let objects = restarted.objects(access);
        objects.release(&fresh, receipt).await.unwrap();
        assert_eq!(
            objects.release(&fresh, release(reference)).await,
            Err(StorageError::Conflict)
        );
        assert_eq!(
            objects.publish(&fresh, original.request.id).await.unwrap(),
            reference
        );
        rejects_open(
            &objects,
            &fresh,
            reference,
            range(0, 0),
            StorageError::Missing,
        )
        .await;
        fs::rename(moved, root).unwrap();
        let next = published(&objects, &fresh, request(location, BYTES), BYTES).await;
        assert_eq!(
            objects
                .release(
                    &fresh,
                    ReleaseRequest {
                        reference: next.reference,
                        ..receipt
                    }
                )
                .await,
            Err(StorageError::Conflict)
        );
        let mut next_open = objects
            .open_range(&fresh, next.reference, range(0, 1))
            .await
            .unwrap();
        assert_eq!(drain(&mut *next_open).await, &BYTES[..1]);
    })
    .await;
}

#[tokio::test]
async fn competing_release_requests_and_opens_have_one_ordered_live_decision() {
    on_both_engines(async |fixture| {
        let registry = fixture.connect().await;
        let other = fixture.connect().await;
        let location = registry.register(ROOT, "Local").await.unwrap().id;
        let owner = Uuid::new_v4().into();
        let (grant, access) = bind_owner(owner);
        let (peer, another_access) = bind_owner(owner);
        let objects = registry.objects(access);
        let second = other.objects(another_access);
        let reference = published(&objects, &grant, request(location, BYTES), BYTES)
            .await
            .reference;
        let first = release(reference);
        let competitor = release(reference);
        let (open, a, b) = tokio::join!(
            objects.open_range(&grant, reference, range(0, reference.content.bytes)),
            objects.release(&grant, first),
            second.release(&peer, competitor)
        );
        let winner = match (a, b) {
            (Ok(()), Err(StorageError::Conflict)) => first,
            (Err(StorageError::Conflict), Ok(())) => competitor,
            other => panic!("one release decision must win: {other:?}"),
        };
        match open {
            Ok(mut reader) => assert_eq!(drain(&mut *reader).await, BYTES),
            Err(error) => assert_eq!(error, StorageError::Missing),
        }
        objects.release(&grant, winner).await.unwrap();
        rejects_open(
            &second,
            &peer,
            reference,
            range(0, 0),
            StorageError::Missing,
        )
        .await;
    })
    .await;
}

#[tokio::test]
async fn racing_to_reuse_a_release_id_cannot_release_two_objects() {
    on_both_engines(async |fixture| {
        let registry = fixture.connect().await;
        let location = registry.register(ROOT, "Local").await.unwrap().id;
        let (grant, access) = bind_owner(Uuid::new_v4().into());
        let objects = registry.objects(access);
        let a = published(&objects, &grant, request(location, BYTES), BYTES)
            .await
            .reference;
        let b = published(&objects, &grant, request(location, BYTES), BYTES)
            .await
            .reference;
        let first = release(a);
        let second = ReleaseRequest {
            reference: b,
            ..first
        };
        let (a, b) = tokio::join!(
            objects.release(&grant, first),
            objects.release(&grant, second)
        );
        let (winner, loser) = match (a, b) {
            (Ok(()), Err(StorageError::Conflict)) => (first, second),
            (Err(StorageError::Conflict), Ok(())) => (second, first),
            other => panic!("one release ID must name only one reference: {other:?}"),
        };
        objects.release(&grant, winner).await.unwrap();
        assert_eq!(
            objects.release(&grant, loser).await,
            Err(StorageError::Conflict)
        );
        rejects_open(
            &objects,
            &grant,
            winner.reference,
            range(0, 0),
            StorageError::Missing,
        )
        .await;
        let mut live = objects
            .open_range(&grant, loser.reference, range(0, 2))
            .await
            .unwrap();
        assert_eq!(drain(&mut *live).await, &BYTES[..2]);
    })
    .await;
}
