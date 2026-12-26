use std::time::{Duration, UNIX_EPOCH};

use prism3d_contracts::storage::objects_v1::LocationId;
use prism3d_storage::registry::{
    PlacementPolicy, TierPreview, TierTransition, TierTrigger, TierUnit,
};

use super::*;

fn policy(initial: LocationId, destination: LocationId, trigger: TierTrigger) -> PlacementPolicy {
    PlacementPolicy {
        initial,
        transition: Some(TierTransition {
            destination,
            trigger,
        }),
    }
}

#[tokio::test]
async fn only_an_explicit_due_rule_can_propose_moving_a_finalized_version() {
    on_both_engines(async |fixture| {
        let registry = fixture.connect().await;
        let source = registry.register(ROOT, "Source").await.unwrap().id;
        let archive = registry.register(OTHER, "Archive").await.unwrap().id;
        let (grant, access) = bind_owner(Uuid::new_v4().into());
        let objects = registry.objects(access);
        let saved = published(&objects, &grant, request(source, BYTES), BYTES).await;
        let finalized_at = UNIX_EPOCH + Duration::from_secs(60);
        let age = Duration::from_secs(600);
        let due = finalized_at + age;
        let unit = TierUnit::Finalized {
            reference: saved.reference,
            finalized_at,
        };
        let rule = policy(source, archive, TierTrigger::Age(age));
        let changed_default = PlacementPolicy {
            initial: archive,
            transition: None,
        };
        for (policy, candidate, now) in [
            (changed_default, unit, due),
            (rule, TierUnit::ActiveCapture, due),
            (rule, unit, UNIX_EPOCH),
            (rule, unit, due - Duration::from_nanos(1)),
        ] {
            assert_eq!(
                objects
                    .preview_tiering(&grant, policy, candidate, now)
                    .await,
                Ok(TierPreview::Stay)
            );
        }
        assert_eq!(
            objects.preview_tiering(&grant, rule, unit, due).await,
            Ok(TierPreview::WouldMove {
                destination: archive,
                versions: 1,
                charge_bytes: 4096
            })
        );
        assert!(candidates(fixture.path(OTHER)).is_empty());
        let mut reader = objects
            .open_range(&grant, saved.reference, range(0, BYTES.len() as u64))
            .await
            .unwrap();
        assert_eq!(drain(&mut *reader).await, BYTES);
    })
    .await;
}

#[tokio::test]
async fn pressure_uses_pending_charges_and_the_whole_collection_must_fit() {
    on_both_engines(async |fixture| {
        let registry = fixture
            .connect()
            .await
            .with_local_quota(ROOT, 16_384)
            .unwrap()
            .with_local_quota(OTHER, 8192)
            .unwrap();
        let source = registry.register(ROOT, "Source").await.unwrap().id;
        let archive = registry.register(OTHER, "Archive").await.unwrap().id;
        let (grant, access) = bind_owner(Uuid::new_v4().into());
        let objects = registry.objects(access);
        let a = published(&objects, &grant, request(source, BYTES), BYTES).await;
        let b = published(&objects, &grant, request(source, BYTES), BYTES).await;
        let rule = policy(source, archive, TierTrigger::AvailableBytesAtMost(4096));
        // One reference appears twice, while two distinct versions have equal bytes.
        let unit = TierUnit::Collection {
            references: &[a.reference, b.reference, a.reference],
            eligible_since: UNIX_EPOCH,
        };
        let preview = || objects.preview_tiering(&grant, rule, unit, UNIX_EPOCH);
        assert_eq!(preview().await, Ok(TierPreview::Stay));
        let (other, access) = bind_owner(Uuid::new_v4().into());
        let peer = registry.objects(access);
        let pressure = request(source, b"");
        peer.reserve(&other, pressure).await.unwrap();
        assert_eq!(
            preview().await,
            Ok(TierPreview::WouldMove {
                destination: archive,
                versions: 2,
                charge_bytes: 8192
            })
        );
        // Preview did not reserve the last space. Another owner can take it.
        peer.reserve(&other, request(archive, b"")).await.unwrap();
        assert_eq!(
            preview().await,
            Ok(TierPreview::Blocked {
                location: archive,
                reason: StorageError::Capacity
            })
        );
        peer.abandon(&other, pressure.id).await.unwrap();
        assert_eq!(preview().await, Ok(TierPreview::Stay));
        assert!(candidates(fixture.path(OTHER)).is_empty());
    })
    .await;
}

#[tokio::test]
async fn a_preview_refuses_foreign_stale_mixed_or_inconsistent_versions() {
    on_both_engines(async |fixture| {
        let registry = fixture.connect().await;
        let source = registry.register(ROOT, "Source").await.unwrap().id;
        let archive = registry.register(OTHER, "Archive").await.unwrap().id;
        let (grant, access) = bind_owner(Uuid::new_v4().into());
        let objects = registry.objects(access);
        let (foreign, access) = bind_owner(Uuid::new_v4().into());
        let peer = registry.objects(access);
        let saved = published(&objects, &grant, request(source, BYTES), BYTES)
            .await
            .reference;
        let other = published(&objects, &grant, request(archive, BYTES), BYTES)
            .await
            .reference;
        let trigger = TierTrigger::Age(Duration::ZERO);
        let rule = policy(source, archive, trigger);
        let invalid = policy(source, source, trigger);
        let unit = TierUnit::Finalized {
            reference: saved,
            finalized_at: UNIX_EPOCH,
        };
        assert_eq!(
            objects
                .preview_tiering(&foreign, invalid, unit, UNIX_EPOCH)
                .await,
            Err(StorageError::Forbidden)
        );
        assert_eq!(
            objects
                .preview_tiering(&grant, invalid, unit, UNIX_EPOCH)
                .await,
            Err(StorageError::Conflict)
        );
        assert_eq!(
            peer.preview_tiering(&foreign, rule, unit, UNIX_EPOCH).await,
            Err(StorageError::Missing)
        );
        let mut changed = saved;
        changed.content.bytes += 1;
        for references in [&[][..], &[saved, other], &[saved, changed]] {
            let collection = TierUnit::Collection {
                references,
                eligible_since: UNIX_EPOCH,
            };
            assert_eq!(
                objects
                    .preview_tiering(&grant, rule, collection, UNIX_EPOCH)
                    .await,
                Err(StorageError::Conflict)
            );
        }
        objects.release(&grant, release(saved)).await.unwrap();
        assert_eq!(
            objects
                .preview_tiering(&grant, rule, unit, UNIX_EPOCH)
                .await,
            Err(StorageError::Missing)
        );
    })
    .await;
}

#[tokio::test]
async fn missing_and_substituted_mounts_block_the_named_tier_without_fallback() {
    on_both_engines(async |fixture| {
        let registry = fixture.connect().await;
        let source = registry.register(ROOT, "Source").await.unwrap().id;
        let archive = registry.register(OTHER, "Archive").await.unwrap().id;
        let (grant, access) = bind_owner(Uuid::new_v4().into());
        let objects = registry.objects(access);
        let saved = published(&objects, &grant, request(source, BYTES), BYTES).await;
        let unit = TierUnit::Finalized {
            reference: saved.reference,
            finalized_at: UNIX_EPOCH,
        };
        let rule = policy(source, archive, TierTrigger::Age(Duration::ZERO));
        let preview = || objects.preview_tiering(&grant, rule, unit, UNIX_EPOCH);
        for (location, path) in [(archive, fixture.path(OTHER)), (source, fixture.path(ROOT))] {
            let offline = path.with_extension("offline");
            fs::rename(path, &offline).unwrap();
            assert_eq!(
                preview().await,
                Ok(TierPreview::Blocked {
                    location,
                    reason: StorageError::Unavailable
                })
            );
            fs::create_dir(path).unwrap();
            assert_eq!(
                preview().await,
                Ok(TierPreview::Blocked {
                    location,
                    reason: StorageError::WrongRoot
                })
            );
            assert_eq!(fs::read_dir(path).unwrap().count(), 0);
            fs::remove_dir(path).unwrap();
            fs::rename(offline, path).unwrap();
        }
    })
    .await;
}
