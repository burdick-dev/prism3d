use prism3d_storage::registry::{TierPreview, TierUnit};
use sha2::{Digest, Sha256};

use super::*;

async fn select(
    registry: &LocalRegistry,
    case: &CopyCase,
    placement: PlacementPolicy,
) -> TransferRequest {
    let (issuer, audience) = bind_caller_audience();
    let caller = issuer.issue(ProfileId::from(Uuid::new_v4()));
    let prior = case.transfer.assignment;
    let saved = registry
        .admin(&Host(audience))
        .save_policy(&caller, Some(prior.policy), "Archive", placement)
        .await
        .unwrap();
    let (grant, access) = bind_owner(case.owner);
    let assignment = registry
        .objects(access)
        .assign_policy(&grant, prior.subject, Some(prior), saved.version)
        .await
        .unwrap();
    TransferRequest {
        id: Uuid::new_v4().into(),
        assignment,
        ..case.transfer
    }
}

#[tokio::test]
async fn a_new_default_stays_put_until_an_approved_pressure_rule_is_due() {
    on_both_engines(async |fixture| {
        let registry = single_slot(&fixture)
            .await
            .with_local_quota(ROOT, 12_288)
            .unwrap();
        let mut case = setup(&registry).await;
        let (grant, access) = bind_owner(case.owner);
        let objects = registry.objects(access);
        let default_only = PlacementPolicy {
            initial: case.destination,
            transition: None,
        };
        case.transfer = select(&registry, &case, default_only).await;
        assert_eq!(
            run_once(&objects, &grant, case.transfer).await,
            TierOutcome::Stay
        );
        assert_eq!(
            objects.transfer_status(&grant, case.transfer).await,
            Err(StorageError::Missing)
        );
        let source = case.original.location;
        let policy = PlacementPolicy {
            initial: source,
            transition: Some(TierTransition {
                destination: case.destination,
                trigger: TierTrigger::AvailableBytesAtMost(4096),
            }),
        };
        let copy = select(&registry, &case, policy).await;
        assert_eq!(run_once(&objects, &grant, copy).await, TierOutcome::Stay);
        let (other, access) = bind_owner(Uuid::new_v4().into());
        let peer = registry.objects(access);
        let pending = request(source, b"");
        peer.reserve(&other, pending).await.unwrap();
        let unit = TierUnit::Finalized {
            reference: copy.reference,
            finalized_at: UNIX_EPOCH,
        };
        assert_eq!(
            objects
                .preview_assignment(&grant, copy.assignment, unit, due())
                .await,
            Ok(TierPreview::WouldMove {
                destination: case.destination,
                versions: 1,
                charge_bytes: 4096
            })
        );
        assert!(candidates(fixture.path(OTHER)).is_empty());
        assert_eq!(
            run_once(&objects, &grant, copy).await,
            TierOutcome::Switched
        );
        peer.abandon(&other, pending.id).await.unwrap();
        rejects_open(
            &peer,
            &other,
            copy.reference,
            range(0, 0),
            StorageError::Missing,
        )
        .await;
        fs::rename(
            fixture.path(ROOT),
            fixture.path(ROOT).with_extension("offline"),
        )
        .unwrap();
        let mut reader = objects
            .open_range(&grant, copy.reference, range(0, BYTES.len() as u64))
            .await
            .unwrap();
        assert_eq!(drain(&mut *reader).await, BYTES);
    })
    .await;
}

#[tokio::test]
async fn replacing_a_rule_after_verification_blocks_the_old_intent_across_restart() {
    on_both_engines(async |fixture| {
        let registry = single_slot(&fixture).await;
        let case = setup(&registry).await;
        let (grant, access) = bind_owner(case.owner);
        let objects = registry.objects(access);
        let copy = case.transfer;
        objects.reserve_transfer(&grant, copy, due()).await.unwrap();
        objects.copy_transfer(&grant, copy).await.unwrap();
        let files = candidates(fixture.path(OTHER));
        let replacement = PlacementPolicy {
            initial: case.destination,
            transition: None,
        };
        let new = select(&registry, &case, replacement).await;
        drop(registry);

        let registry = single_slot(&fixture).await;
        let (grant, access) = bind_owner(case.owner);
        let objects = registry.objects(access);
        assert_eq!(
            run_once(&objects, &grant, copy).await,
            TierOutcome::Blocked {
                step: TierStep::Switch,
                reason: StorageError::Conflict
            }
        );
        assert_eq!(run_once(&objects, &grant, new).await, TierOutcome::Stay);
        assert_eq!(
            objects.transfer_status(&grant, copy).await,
            Ok(TransferStatus::Verified)
        );
        assert_eq!(candidates(fixture.path(OTHER)), files);
        fs::rename(
            fixture.path(OTHER),
            fixture.path(OTHER).with_extension("offline"),
        )
        .unwrap();
        let mut reader = objects
            .open_range(&grant, copy.reference, range(0, BYTES.len() as u64))
            .await
            .unwrap();
        assert_eq!(drain(&mut *reader).await, BYTES);
    })
    .await;
}

#[tokio::test]
async fn a_snapshot_hold_keeps_the_listed_source_through_switch_restart_and_owner_release() {
    on_both_engines(async |fixture| {
        let registry = single_slot(&fixture)
            .await
            .with_local_quota(ROOT, 4096)
            .unwrap();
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
        // The external coordinator outlives Storage. This models an existing
        // hold, not snapshot creation or durable pin acquisition (#622).
        let coordinator = Coordinator(Arc::new(Mutex::new(target)));
        let hold = coordinator.0.lock().await;
        let listed = candidates(fixture.path(ROOT)).pop().unwrap();
        assert_eq!(guessed_reference(&listed, case.original), copy.reference);
        let (grant, access) = bind_owner(case.owner);
        let objects = registry.objects(access);
        let mut prior = objects
            .open_range(&grant, copy.reference, range(4, 5))
            .await
            .unwrap();
        assert_eq!(
            run_once(&objects, &grant, copy).await,
            TierOutcome::Switched
        );
        assert_eq!(drain(&mut *prior).await, b"exact");
        drop((prior, registry));

        let registry = single_slot(&fixture)
            .await
            .with_local_quota(ROOT, 4096)
            .unwrap()
            .with_reclaim_coordinator(Box::new(coordinator.clone()));
        let (grant, access) = bind_owner(case.owner);
        let objects = registry.objects(access);
        assert_eq!(
            objects.transfer_status(&grant, copy).await,
            Ok(TransferStatus::Switched)
        );
        objects.release(&grant, release).await.unwrap();
        rejects_open(
            &objects,
            &grant,
            copy.reference,
            range(0, 0),
            StorageError::Missing,
        )
        .await;
        assert_eq!(
            objects.reclaim_local(&grant, release).await,
            Err(StorageError::Conflict)
        );
        let bytes = fs::read(&listed).unwrap();
        assert_eq!(bytes, BYTES);
        assert_eq!(
            Sha256::digest(&bytes).as_slice(),
            hold.release.reference.content.sha256
        );
        drop(hold);
        // Dropping one protection cannot retire the transfer or credit quota.
        assert_eq!(
            objects.reclaim_local(&grant, release).await,
            Err(StorageError::Uncertain)
        );
        assert_eq!(fs::read(listed).unwrap(), BYTES);
        for location in [case.original.location, case.destination] {
            assert_eq!(
                objects.reserve(&grant, request(location, b"")).await,
                Err(StorageError::Capacity)
            );
        }
    })
    .await;
}
