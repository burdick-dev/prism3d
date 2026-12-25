#![cfg(all(feature = "registry", any(target_os = "linux", target_os = "macos")))]

#[path = "writes/abandon.rs"]
mod abandon;
mod common;
#[path = "writes/publication.rs"]
mod publication;
#[path = "writes/s3.rs"]
mod s3;

use std::fs;
use std::path::{Path, PathBuf};

use common::{OTHER, ROOT, on_both_engines};
use prism3d_contracts::storage::objects_v1::{
    ByteStream, Content, LocationId, Operation, OwnerId, StorageError, WriteRequest, WriteStatus,
    bind_owner,
};
use sha2::{Digest, Sha256};
use tokio::sync::oneshot;
use uuid::Uuid;

const BYTES: &[u8] = b"one exact private byte version";

fn request(location: LocationId, bytes: &[u8]) -> WriteRequest {
    WriteRequest {
        id: Uuid::new_v4().into(),
        location,
        content: Content {
            bytes: bytes.len() as u64,
            sha256: Sha256::digest(bytes).into(),
        },
    }
}

fn candidates(root: &Path) -> Vec<PathBuf> {
    fs::read_dir(root)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.file_name().unwrap() != ".prism3d-storage")
        .collect()
}

struct Slice<'a>(&'a [u8]);

impl ByteStream for Slice<'_> {
    fn read<'a>(&'a mut self, buffer: &'a mut [u8]) -> Operation<'a, usize> {
        Box::pin(async move {
            let count = buffer.len().min(self.0.len());
            let (next, tail) = self.0.split_at(count);
            buffer[..count].copy_from_slice(next);
            self.0 = tail;
            Ok(count)
        })
    }
}

struct NeverRead;

impl ByteStream for NeverRead {
    fn read<'a>(&'a mut self, _: &'a mut [u8]) -> Operation<'a, usize> {
        panic!("a rejected stage must not consume input");
    }
}

#[tokio::test]
async fn foreign_and_reminted_grants_are_refused_before_destination_or_write_lookup() {
    on_both_engines(async |fixture| {
        let registry = fixture.connect().await;
        let location = registry.register(ROOT, "Local").await.unwrap().id;
        let owner = OwnerId::from(Uuid::new_v4());
        let (grant, access) = bind_owner(owner);
        let (reminted, _) = bind_owner(owner);
        let (foreign, foreign_access) = bind_owner(Uuid::new_v4().into());
        let writes = registry.objects(access);
        let other = registry.objects(foreign_access);
        let intent = request(location, BYTES);
        writes.reserve(&grant, intent).await.unwrap();

        let root = fixture.path(ROOT);
        let offline = root.with_extension("offline");
        fs::rename(root, &offline).unwrap();
        for wrong in [&foreign, &reminted] {
            assert_eq!(
                writes.check_location(wrong, location).await,
                Err(StorageError::Forbidden)
            );
            assert_eq!(
                writes.reserve(wrong, intent).await,
                Err(StorageError::Forbidden)
            );
            assert_eq!(
                writes.write_status(wrong, intent.id).await,
                Err(StorageError::Forbidden)
            );
            assert_eq!(
                writes.stage(wrong, intent.id, &mut NeverRead).await,
                Err(StorageError::Forbidden)
            );
            assert_eq!(
                writes.verify(wrong, intent.id).await,
                Err(StorageError::Forbidden)
            );
        }
        assert_eq!(
            writes.check_location(&grant, location).await,
            Err(StorageError::Unavailable)
        );
        assert_eq!(
            other.write_status(&foreign, intent.id).await,
            Err(StorageError::Missing)
        );
        assert_eq!(
            other.stage(&foreign, intent.id, &mut NeverRead).await,
            Err(StorageError::Missing)
        );
        assert_eq!(
            other.verify(&foreign, intent.id).await,
            Err(StorageError::Missing)
        );
        fs::rename(offline, root).unwrap();

        // The same owner-chosen ID and digest do not share physical bytes or progress.
        other.reserve(&foreign, intent).await.unwrap();
        other
            .stage(&foreign, intent.id, &mut Slice(BYTES))
            .await
            .unwrap();
        other.verify(&foreign, intent.id).await.unwrap();
        assert_eq!(
            writes.write_status(&grant, intent.id).await.unwrap(),
            WriteStatus::Reserved
        );
        writes
            .stage(&grant, intent.id, &mut Slice(BYTES))
            .await
            .unwrap();
        assert_eq!(candidates(root).len(), 2);
    })
    .await;
}

#[tokio::test]
async fn exact_retry_keeps_its_original_binding_and_candidate_across_restart() {
    on_both_engines(async |fixture| {
        let registry = fixture.connect().await;
        let location = registry.register(ROOT, "Original").await.unwrap();
        let other = registry.register(OTHER, "Other").await.unwrap();
        let owner = Uuid::new_v4().into();
        let (grant, access) = bind_owner(owner);
        let writes = registry.objects(access);
        let payload = vec![0x9b; 70_001]; // More than one staging buffer.
        let intent = request(location.id, &payload);
        assert_eq!(
            writes.reserve(&grant, intent).await.unwrap(),
            WriteStatus::Reserved
        );
        assert_eq!(
            writes.verify(&grant, intent.id).await,
            Err(StorageError::Conflict)
        );
        writes
            .stage(&grant, intent.id, &mut Slice(&payload))
            .await
            .unwrap();
        assert_eq!(
            writes.reserve(&grant, intent).await.unwrap(),
            WriteStatus::Staged
        );
        assert_eq!(
            writes.stage(&grant, intent.id, &mut NeverRead).await,
            Err(StorageError::Conflict)
        );
        writes.verify(&grant, intent.id).await.unwrap();
        registry
            .rename(location.id, location.revision, "Renamed")
            .await
            .unwrap();
        let files = candidates(fixture.path(ROOT));
        assert_eq!(files.len(), 1);
        assert_eq!(fs::read(&files[0]).unwrap(), payload);
        drop(registry);

        let restarted = fixture.connect().await;
        let (fresh, access) = bind_owner(owner);
        let writes = restarted.objects(access);
        assert_eq!(
            writes.write_status(&grant, intent.id).await,
            Err(StorageError::Forbidden)
        );
        for changed in [
            WriteRequest {
                location: other.id,
                ..intent
            },
            WriteRequest {
                content: Content {
                    bytes: 0,
                    ..intent.content
                },
                ..intent
            },
            WriteRequest {
                content: Content {
                    sha256: [0; 32],
                    ..intent.content
                },
                ..intent
            },
        ] {
            assert_eq!(
                writes.reserve(&fresh, changed).await,
                Err(StorageError::Conflict)
            );
        }
        assert_eq!(
            writes.reserve(&fresh, intent).await.unwrap(),
            WriteStatus::Verified
        );
        writes.verify(&fresh, intent.id).await.unwrap();
        assert_eq!(candidates(fixture.path(ROOT)), files);
        assert!(candidates(fixture.path(OTHER)).is_empty());
    })
    .await;
}

#[tokio::test]
async fn competing_charge_transactions_allow_only_one_reservation_that_fits() {
    on_both_engines(async |fixture| {
        let first = fixture.connect().await;
        let second = fixture.connect().await;
        let (grant, access) = bind_owner(Uuid::new_v4().into());
        let (other_grant, other_access) = bind_owner(Uuid::new_v4().into());
        let a = first.objects(access);
        let b = second.objects(other_access);
        let left = request(first.register(ROOT, "Left").await.unwrap().id, b"");
        let right = request(second.register(OTHER, "Right").await.unwrap().id, b"");

        // These disposable roots are on the same filesystem. No large files
        // are written: only the requested byte counts take part in the race.
        let stat = rustix::fs::statvfs(fixture.path(ROOT)).unwrap();
        let large = (stat.f_bavail * stat.f_frsize / 4) * 3;
        let with_size = |intent: WriteRequest, bytes| WriteRequest {
            content: Content {
                bytes,
                ..intent.content
            },
            ..intent
        };
        assert_eq!(
            a.reserve(&grant, with_size(left, u64::MAX)).await,
            Err(StorageError::Capacity)
        );
        let (first, second) = tokio::join!(
            a.reserve(&grant, with_size(left, large)),
            b.reserve(&other_grant, with_size(right, large)),
        );
        let (winner, winner_grant, won, loser, loser_grant, lost) = match (first, second) {
            (Ok(WriteStatus::Reserved), Err(StorageError::Capacity)) => {
                (&a, &grant, left, &b, &other_grant, right)
            }
            (Err(StorageError::Capacity), Ok(WriteStatus::Reserved)) => {
                (&b, &other_grant, right, &a, &grant, left)
            }
            other => panic!("expected one reservation without overcommit: {other:?}"),
        };
        assert_eq!(
            winner
                .reserve(winner_grant, with_size(won, large))
                .await
                .unwrap(),
            WriteStatus::Reserved
        );
        assert_eq!(
            loser.write_status(loser_grant, lost.id).await,
            Err(StorageError::Missing)
        );
        assert_eq!(
            loser.reserve(loser_grant, lost).await.unwrap(),
            WriteStatus::Reserved
        );
    })
    .await;
}

#[tokio::test]
async fn concurrent_identical_reservations_share_one_charge() {
    on_both_engines(async |fixture| {
        let first = fixture.connect().await;
        let second = fixture.connect().await;
        let location = first.register(ROOT, "Local").await.unwrap().id;
        let owner = Uuid::new_v4().into();
        let (grant, access) = bind_owner(owner);
        let (second_grant, second_access) = bind_owner(owner);
        let a = first.objects(access);
        let b = second.objects(second_access);
        let stat = rustix::fs::statvfs(fixture.path(ROOT)).unwrap();
        let mut intent = request(location, b"");
        intent.content.bytes = (stat.f_bavail * stat.f_frsize / 4) * 3;
        let (left, right) =
            tokio::join!(a.reserve(&grant, intent), b.reserve(&second_grant, intent));
        assert_eq!(left, Ok(WriteStatus::Reserved));
        assert_eq!(right, left);
    })
    .await;
}

struct BrokenStream(Slice<'static>);

impl ByteStream for BrokenStream {
    fn read<'a>(&'a mut self, buffer: &'a mut [u8]) -> Operation<'a, usize> {
        if self.0.0.is_empty() {
            return Box::pin(async { Err(StorageError::Unavailable) });
        }
        self.0.read(buffer)
    }
}

#[tokio::test]
async fn a_known_incomplete_stream_is_discarded_before_retrying_the_same_intent() {
    on_both_engines(async |fixture| {
        let registry = fixture.connect().await;
        let location = registry.register(ROOT, "Local").await.unwrap().id;
        let (grant, access) = bind_owner(Uuid::new_v4().into());
        let writes = registry.objects(access);
        let intent = request(location, BYTES);
        writes.reserve(&grant, intent).await.unwrap();
        let overlong = [BYTES, b"x"].concat();
        let mut cases: [(&mut dyn ByteStream, StorageError); 3] = [
            (&mut Slice(b"short"), StorageError::Unverified),
            (&mut Slice(&overlong), StorageError::Unverified),
            (
                &mut BrokenStream(Slice(b"partial")),
                StorageError::Unavailable,
            ),
        ];
        for (source, expected) in &mut cases {
            assert_eq!(
                writes.stage(&grant, intent.id, *source).await,
                Err(*expected)
            );
            assert!(candidates(fixture.path(ROOT)).is_empty());
            assert_eq!(
                writes.write_status(&grant, intent.id).await.unwrap(),
                WriteStatus::Reserved
            );
        }
        writes
            .stage(&grant, intent.id, &mut Slice(BYTES))
            .await
            .unwrap();
        writes.verify(&grant, intent.id).await.unwrap();
        assert_eq!(fs::read(&candidates(fixture.path(ROOT))[0]).unwrap(), BYTES);
    })
    .await;
}

#[tokio::test]
async fn verification_reopens_the_exact_candidate_and_refuses_corruption_or_substitution() {
    on_both_engines(async |fixture| {
        let registry = fixture.connect().await;
        let location = registry.register(ROOT, "Local").await.unwrap().id;
        let (grant, access) = bind_owner(Uuid::new_v4().into());
        let writes = registry.objects(access);
        let intent = request(location, BYTES);
        writes.reserve(&grant, intent).await.unwrap();
        writes
            .stage(&grant, intent.id, &mut Slice(BYTES))
            .await
            .unwrap();
        let staged = candidates(fixture.path(ROOT)).pop().unwrap();
        let displaced = fixture.path(OTHER).join("displaced");
        fs::rename(&staged, displaced).unwrap();
        assert_eq!(
            writes.verify(&grant, intent.id).await,
            Err(StorageError::Uncertain)
        );
        for payload in [b"too short".as_slice(), &vec![b'x'; BYTES.len()]] {
            fs::write(&staged, payload).unwrap();
            assert_eq!(
                writes.verify(&grant, intent.id).await,
                Err(StorageError::Unverified)
            );
        }
        fs::write(&staged, BYTES).unwrap();
        assert_eq!(
            writes.verify(&grant, intent.id).await,
            Err(StorageError::Uncertain)
        );
        assert_eq!(
            writes.write_status(&grant, intent.id).await.unwrap(),
            WriteStatus::Staged
        );
    })
    .await;
}

struct Paused<'a> {
    bytes: Slice<'a>,
    pause: Option<Pause>,
}

struct Pause(
    oneshot::Sender<()>,
    oneshot::Receiver<Result<(), StorageError>>,
);

impl ByteStream for Paused<'_> {
    fn read<'a>(&'a mut self, buffer: &'a mut [u8]) -> Operation<'a, usize> {
        if !self.bytes.0.is_empty() {
            return self.bytes.read(buffer);
        }
        let pause = self.pause.take();
        Box::pin(async move {
            if let Some(Pause(reached, resume)) = pause {
                reached.send(()).unwrap();
                resume.await.unwrap()?;
            }
            Ok(0)
        })
    }
}

#[tokio::test]
async fn staging_pins_the_verified_root_and_concurrent_staging_cannot_replace_it() {
    on_both_engines(async |fixture| {
        let registry = fixture.connect().await;
        let concurrent = fixture.connect().await;
        let location = registry.register(ROOT, "Local").await.unwrap().id;
        let owner = Uuid::new_v4().into();
        let (grant, access) = bind_owner(owner);
        let (second_grant, second_access) = bind_owner(owner);
        let writes = registry.objects(access);
        let second = concurrent.objects(second_access);
        let intent = request(location, BYTES);
        writes.reserve(&grant, intent).await.unwrap();
        let empty_write = request(location, b"");
        writes.reserve(&grant, empty_write).await.unwrap();
        let (entered, ready) = oneshot::channel();
        let (resume, until) = oneshot::channel();
        let mut source = Paused {
            bytes: Slice(BYTES),
            pause: Some(Pause(entered, until)),
        };
        let path = fixture.path(ROOT);
        let moved = path.with_extension("moved");
        let intervene = async {
            ready.await.unwrap();
            assert_eq!(
                second.stage(&second_grant, intent.id, &mut NeverRead).await,
                Err(StorageError::Conflict)
            );
            assert_eq!(
                second.verify(&second_grant, intent.id).await,
                Err(StorageError::Uncertain)
            );
            assert_eq!(
                second.publish(&second_grant, intent.id).await,
                Err(StorageError::Uncertain)
            );
            fs::rename(path, &moved).unwrap();
            resume.send(Ok(())).unwrap();
        };
        let (receipt, ()) = tokio::join!(writes.stage(&grant, intent.id, &mut source), intervene);
        receipt.unwrap();
        assert_eq!(
            writes.verify(&grant, intent.id).await,
            Err(StorageError::Unavailable)
        );
        assert_eq!(
            writes.stage(&grant, empty_write.id, &mut NeverRead).await,
            Err(StorageError::Unavailable)
        );
        fs::create_dir(path).unwrap();
        assert_eq!(
            writes.verify(&grant, intent.id).await,
            Err(StorageError::WrongRoot)
        );
        assert_eq!(
            writes.stage(&grant, empty_write.id, &mut NeverRead).await,
            Err(StorageError::WrongRoot)
        );
        assert_eq!(
            writes.reserve(&grant, request(location, b"new")).await,
            Err(StorageError::WrongRoot)
        );
        assert_eq!(path.read_dir().unwrap().count(), 0);
        assert_eq!(fs::read(&candidates(&moved)[0]).unwrap(), BYTES);

        fs::remove_dir(path).unwrap();
        fs::rename(moved, path).unwrap();
        writes.verify(&grant, intent.id).await.unwrap();
        writes
            .stage(&grant, empty_write.id, &mut Slice(b""))
            .await
            .unwrap();
        writes.verify(&grant, empty_write.id).await.unwrap();
    })
    .await;
}

#[tokio::test]
async fn a_cancelled_attempt_remains_uncertain_after_a_fresh_connection() {
    on_both_engines(async |fixture| {
        let registry = fixture.connect().await.with_local_quota(ROOT, 4096).unwrap();
        let location = registry.register(ROOT, "Local").await.unwrap().id;
        let owner = Uuid::new_v4().into();
        let (grant, access) = bind_owner(owner);
        let writes = registry.objects(access);
        let intent = request(location, BYTES);
        writes.reserve(&grant, intent).await.unwrap();
        let (entered, ready) = oneshot::channel();
        let (_resume, until) = oneshot::channel();
        let mut source = Paused {
            bytes: Slice(b"only a prefix"),
            pause: Some(Pause(entered, until)),
        };
        tokio::select! {
            result = writes.stage(&grant, intent.id, &mut source) => panic!("stage completed: {result:?}"),
            ready = ready => ready.unwrap(),
        }
        drop(registry);
        let restarted = fixture.connect().await.with_local_quota(ROOT, 4096).unwrap();
        let (fresh, access) = bind_owner(owner);
        let writes = restarted.objects(access);
        assert_eq!(writes.write_status(&fresh, intent.id).await, Err(StorageError::Uncertain));
        assert_eq!(writes.reserve(&fresh, intent).await, Err(StorageError::Uncertain));
        assert_eq!(writes.stage(&fresh, intent.id, &mut NeverRead).await, Err(StorageError::Conflict));
        assert_eq!(writes.verify(&fresh, intent.id).await, Err(StorageError::Uncertain));
        writes.abandon(&fresh, intent.id).await.unwrap();
        assert_eq!(writes.write_status(&fresh, intent.id).await, Ok(WriteStatus::Abandoned));
        assert_eq!(writes.reserve(&fresh, request(location, BYTES)).await, Err(StorageError::Capacity));
    })
    .await;
}

#[tokio::test]
async fn failure_cleanup_does_not_discard_a_replacement_leaf() {
    on_both_engines(async |fixture| {
        let registry = fixture.connect().await;
        let location = registry.register(ROOT, "Local").await.unwrap().id;
        let (grant, access) = bind_owner(Uuid::new_v4().into());
        let writes = registry.objects(access);
        let intent = request(location, BYTES);
        writes.reserve(&grant, intent).await.unwrap();
        let (entered, ready) = oneshot::channel();
        let (resume, until) = oneshot::channel();
        let mut source = Paused {
            bytes: Slice(b"only a prefix"),
            pause: Some(Pause(entered, until)),
        };
        let replace = async {
            ready.await.unwrap();
            let original = candidates(fixture.path(ROOT)).pop().unwrap();
            fs::rename(&original, fixture.path(OTHER).join("displaced")).unwrap();
            fs::write(&original, b"do not remove").unwrap();
            resume.send(Err(StorageError::Unavailable)).unwrap();
            original
        };
        let (result, replacement) =
            tokio::join!(writes.stage(&grant, intent.id, &mut source), replace);
        assert_eq!(result, Err(StorageError::Uncertain));
        assert_eq!(fs::read(replacement).unwrap(), b"do not remove");
        assert_eq!(
            writes.write_status(&grant, intent.id).await,
            Err(StorageError::Uncertain)
        );
    })
    .await;
}
