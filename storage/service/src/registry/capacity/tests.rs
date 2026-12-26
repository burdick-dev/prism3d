use prism3d_contracts::storage::objects_v1::{Content, WriteRequest, WriteStatus, bind_owner};
use sqlx::SqlitePool;
use uuid::Uuid;

use super::*;
use crate::registry::store::{Decision, Reservation};

#[test]
fn only_percentages_follow_the_limit_and_both_use_available_disk_space() {
    use prism3d_contracts::storage::warnings_v1::{Threshold, WarningState};
    let evaluate = |threshold: Threshold, report: &Capacity| {
        threshold.evaluate(report.available_bytes(), report.quota_bytes)
    };

    let percent = Threshold::RemainingPercent(20);
    let fixed = Threshold::RemainingBytes(20_000);
    let mut report = Capacity {
        deployment_limit_bytes: None,
        quota_bytes: Some(100_000),
        charged_bytes: 70_000,
        pending_bytes: 0,
        local: Some(LocalSpace {
            free_bytes: HEADROOM + 30_000,
            headroom_bytes: HEADROOM,
            volume_pending_bytes: 0,
        }),
    };
    assert_eq!(evaluate(percent, &report), WarningState::AboveThreshold);
    assert_eq!(evaluate(fixed, &report), WarningState::AboveThreshold);
    // Disk still allows only 30,000 bytes, even though the quota now allows 130,000.
    report.quota_bytes = Some(200_000);
    assert_eq!(evaluate(percent, &report), WarningState::Low);
    assert_eq!(evaluate(fixed, &report), WarningState::AboveThreshold);
    report.local.as_mut().unwrap().volume_pending_bytes = 10_000;
    assert_eq!(evaluate(fixed, &report), WarningState::Low);
}

#[tokio::test]
async fn a_quota_edit_fences_a_reservation_with_an_older_disk_sample() {
    use crate::registry::store::Limits;
    use prism3d_contracts::storage::warnings_v1::Threshold;

    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().canonicalize().unwrap();
    let pool = SqlitePool::connect("sqlite::memory:").await.unwrap();
    let registry = LocalRegistry::sqlite(pool, [("disk".into(), path)].into())
        .await
        .unwrap();
    let disk = registry.register("disk", "Local").await.unwrap();
    let owner = Uuid::new_v4().into();
    let request = WriteRequest {
        id: Uuid::new_v4().into(),
        location: disk.id,
        content: Content {
            bytes: 8192,
            sha256: [0; 32],
        },
    };
    let binding = registry.store.binding(disk.id).await.unwrap();
    let stale = registry.budget(disk.id, 8192).await.unwrap();
    let limits = Limits::new(Some(4096), Threshold::Off).unwrap();
    registry
        .store
        .save_limits(disk.id, disk.revision, limits)
        .await
        .unwrap();
    assert_eq!(
        registry.capacity_for(&binding).await,
        Err(StorageError::Conflict)
    );
    assert!(matches!(
        registry
            .store
            .reserve(owner, request, 8192, stale, None)
            .await,
        Err(StorageError::Capacity)
    ));
    let fresh = registry.store.binding(disk.id).await.unwrap();
    let report = registry.capacity_for(&fresh).await.unwrap();
    assert_eq!((report.charged_bytes, report.pending_bytes), (0, 0));
}

#[test]
fn only_verified_independent_volumes_escape_the_pending_charge() {
    let mut disk = LocalSpace {
        free_bytes: HEADROOM + 14_000,
        headroom_bytes: HEADROOM,
        volume_pending_bytes: 5000,
    };
    disk.include_peer(1, Ok(2), 50_000);
    assert_eq!(disk.available(), 9000);
    disk.include_peer(1, Ok(1), 4096);
    assert_eq!(disk.available(), 4904);
    disk.include_peer(1, Err(StorageError::WrongRoot), 5000);
    assert_eq!(disk.available(), 0);
    disk.include_peer(1, Err(StorageError::Unavailable), u64::MAX);
    assert_eq!(disk.available(), 0);
}

#[tokio::test]
async fn a_stale_sample_cannot_authorize_a_charge_after_another_reservation() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().canonicalize().unwrap();
    let pool = SqlitePool::connect("sqlite::memory:").await.unwrap();
    let registry = LocalRegistry::sqlite(pool, [("disk".into(), path)].into())
        .await
        .unwrap();
    let location = registry.register("disk", "Local").await.unwrap().id;
    let owner = Uuid::new_v4().into();
    let (grant, access) = bind_owner(owner);
    let objects = registry.objects(access);
    let first = WriteRequest {
        id: Uuid::new_v4().into(),
        location,
        content: Content {
            bytes: 8192,
            sha256: [0; 32],
        },
    };
    let second = WriteRequest {
        id: Uuid::new_v4().into(),
        ..first
    };
    let stale = registry.budget(location, 8192).await.unwrap();
    objects.reserve(&grant, first).await.unwrap();
    assert!(matches!(
        registry
            .store
            .reserve(owner, second, 8192, stale, None)
            .await,
        Ok(Reservation::Resample)
    ));
    assert_eq!(
        objects.write_status(&grant, second.id).await,
        Err(StorageError::Missing)
    );
    objects.reserve(&grant, second).await.unwrap();
    let binding = registry.store.binding(location).await.unwrap();
    let (usage, space) = registry.local_space(&binding).await.unwrap();
    assert_eq!(usage.charged_bytes, 16_384);
    assert_eq!(space.volume_pending_bytes, 16_384);
}

#[tokio::test]
async fn local_limit_configuration_rejects_unknown_roots_and_unrepresentable_limits() {
    let pool = SqlitePool::connect("sqlite::memory:").await.unwrap();
    let registry = LocalRegistry::sqlite(pool.clone(), Default::default())
        .await
        .unwrap();
    assert_eq!(
        registry.with_local_quota("unknown", 100).err(),
        Some(StorageError::Missing)
    );
    let registry = LocalRegistry::sqlite(pool, [("disk".into(), "unused".into())].into())
        .await
        .unwrap();
    assert_eq!(
        registry.with_local_quota("disk", u64::MAX).err(),
        Some(StorageError::Capacity)
    );
}

#[tokio::test]
async fn an_unconfirmed_abandonment_keeps_the_reservation_until_an_exact_retry() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().canonicalize().unwrap();
    let pool = SqlitePool::connect("sqlite::memory:").await.unwrap();
    let registry = LocalRegistry::sqlite(pool.clone(), [("disk".into(), path)].into())
        .await
        .unwrap()
        .with_local_quota("disk", 4096)
        .unwrap();
    let location = registry.register("disk", "Local").await.unwrap().id;
    let (grant, access) = bind_owner(Uuid::new_v4().into());
    let objects = registry.objects(access);
    let intent = WriteRequest {
        id: Uuid::new_v4().into(),
        location,
        content: Content {
            bytes: 4096,
            sha256: [0; 32],
        },
    };
    objects.reserve(&grant, intent).await.unwrap();
    // Force the conditional update to lose without supplying evidence of
    // either terminal outcome. The owner must not infer success or retry I/O.
    sqlx::query(
        "create trigger skip_decision before update of disposition on storage_writes
         begin select raise(ignore); end",
    )
    .execute(&pool)
    .await
    .unwrap();
    assert_eq!(
        objects.abandon(&grant, intent.id).await,
        Err(StorageError::Uncertain)
    );
    let other = WriteRequest {
        id: Uuid::new_v4().into(),
        ..intent
    };
    assert_eq!(
        objects.reserve(&grant, other).await,
        Err(StorageError::Capacity)
    );
    sqlx::query("drop trigger skip_decision")
        .execute(&pool)
        .await
        .unwrap();
    // Even if the decision can now be recorded, losing the accounting
    // update must roll it back so the same request can settle later.
    sqlx::query(
        "create trigger skip_credit before update of charged_bytes on storage_locations
         begin select raise(ignore); end",
    )
    .execute(&pool)
    .await
    .unwrap();
    assert_eq!(
        objects.abandon(&grant, intent.id).await,
        Err(StorageError::Uncertain)
    );
    assert_eq!(
        objects.write_status(&grant, intent.id).await,
        Ok(WriteStatus::Reserved)
    );
    sqlx::query("drop trigger skip_credit")
        .execute(&pool)
        .await
        .unwrap();
    objects.abandon(&grant, intent.id).await.unwrap();
    assert_eq!(
        objects.reserve(&grant, intent).await,
        Ok(WriteStatus::Abandoned)
    );
    assert_eq!(
        objects.reserve(&grant, other).await,
        Ok(WriteStatus::Reserved)
    );
}

#[tokio::test]
async fn a_stale_abandonment_cannot_refund_a_stage_that_already_claimed_the_write() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().canonicalize().unwrap();
    let pool = SqlitePool::connect("sqlite::memory:").await.unwrap();
    let registry = LocalRegistry::sqlite(pool, [("disk".into(), path)].into())
        .await
        .unwrap();
    let location = registry.register("disk", "Local").await.unwrap().id;
    let owner = Uuid::new_v4().into();
    let (grant, access) = bind_owner(owner);
    let objects = registry.objects(access);
    let intent = WriteRequest {
        id: Uuid::new_v4().into(),
        location,
        content: Content {
            bytes: 8192,
            sha256: [0; 32],
        },
    };
    objects.reserve(&grant, intent).await.unwrap();
    let store = &registry.store;
    let observed = store.write(owner, intent.id).await.unwrap().unwrap();
    assert!(store.claim_stage(&observed).await.unwrap());
    // Abandon saw Reserved before the stage claimed the row.
    assert!(store.settle(&observed, Decision::Abandon).await.unwrap());
    let binding = store.binding(location).await.unwrap();
    let (usage, _) = registry.local_space(&binding).await.unwrap();
    assert_eq!((usage.charged_bytes, usage.pending_bytes), (8192, 8192));
    // The late discard resolves the reservation but cannot restore publication.
    assert!(!store.settle(&observed, Decision::Discard).await.unwrap());
    let (usage, _) = registry.local_space(&binding).await.unwrap();
    assert_eq!((usage.charged_bytes, usage.pending_bytes), (0, 0));
    assert_eq!(
        objects.write_status(&grant, intent.id).await,
        Ok(WriteStatus::Abandoned)
    );
}

#[tokio::test]
async fn a_missing_pending_charge_cannot_leave_a_completed_stage_receipt() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().canonicalize().unwrap();
    let pool = SqlitePool::connect("sqlite::memory:").await.unwrap();
    let registry = LocalRegistry::sqlite(pool.clone(), [("disk".into(), path)].into())
        .await
        .unwrap();
    let location = registry.register("disk", "Local").await.unwrap().id;
    let owner = Uuid::new_v4().into();
    let (grant, access) = bind_owner(owner);
    let objects = registry.objects(access);
    let intent = WriteRequest {
        id: Uuid::new_v4().into(),
        location,
        content: Content {
            bytes: 100,
            sha256: [0; 32],
        },
    };
    assert_eq!(
        objects.reserve(&grant, intent).await,
        Ok(WriteStatus::Reserved)
    );
    let store = &registry.store;
    let write = store.write(owner, intent.id).await.unwrap().unwrap();
    assert!(store.claim_stage(&write).await.unwrap());
    // Simulate accounting that no longer agrees with the still-open claim.
    sqlx::query("update storage_locations set pending_bytes = 0")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        store.settle(&write, Decision::Complete(&[1; 32])).await,
        Err(StorageError::Uncertain)
    );
    assert_eq!(
        objects.write_status(&grant, intent.id).await,
        Err(StorageError::Uncertain)
    );
}
