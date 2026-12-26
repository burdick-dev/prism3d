use std::time::UNIX_EPOCH;

use prism3d_contracts::host::identity_v1::{
    Action, Admission, AdmissionTarget, Caller, CallerAudience, Identity, IdentityError, ProfileId,
    bind_caller_audience,
};
use prism3d_storage::registry::{
    PlacementPolicy, PolicySubject, TierTransition, TierTrigger, TransferRequest,
};

use super::*;

pub(in crate::printers::timelapses::managed) struct Admin(
    pub(in crate::printers::timelapses::managed) CallerAudience,
);

impl Identity for Admin {
    fn admit<'a>(
        &'a self,
        _: &'a Caller,
        _: AdmissionTarget,
    ) -> std::pin::Pin<Box<dyn Future<Output = Result<Admission, IdentityError>> + Send + 'a>> {
        Box::pin(async { Err(IdentityError::Forbidden) })
    }

    fn authorize<'a>(
        &'a self,
        caller: &'a Caller,
        action: Action,
    ) -> std::pin::Pin<Box<dyn Future<Output = Result<Admission, IdentityError>> + Send + 'a>> {
        Box::pin(async move {
            assert_eq!(action, Action::Administer);
            Ok(Admission::Profile(*self.0.evidence(caller)?))
        })
    }
}

#[tokio::test]
async fn moving_a_finalized_clip_preserves_the_reader_and_restarted_clip_identity() {
    let db = Database::new().await;
    let pool = &db.pool;
    let disk = Registry::new();
    let registry = disk.connect(4096).await;
    let install = registry.installation().await.unwrap();
    let storage = ClipStorage::new(install.lineage, install.initial, |access| {
        Arc::new(registry.owned_objects(access))
    });
    let (clip, revision) = fixtures::clip(pool, b"exact").await;
    storage.migrate_inline(pool).await.unwrap();
    let saved = link(pool, clip).await;
    let mut prior = Video::find(pool, clip)
        .await
        .unwrap()
        .unwrap()
        .open(pool.clone(), Some(&storage), 1..4)
        .await
        .unwrap();
    let destination = registry.register("archive", "Archive").await.unwrap().id;
    let (issuer, audience) = bind_caller_audience();
    let caller = issuer.issue(ProfileId::from(Uuid::new_v4()));
    let age = Duration::from_secs(60);
    let policy = PlacementPolicy {
        initial: install.initial,
        transition: Some(TierTransition {
            destination,
            trigger: TierTrigger::Age(age),
        }),
    };
    let saved_policy = registry
        .admin(&Admin(audience))
        .save_policy(&caller, None, "Cold", policy)
        .await
        .unwrap();
    let (grant, access) = bind_owner(MACHINES.into());
    let objects = registry.objects(access);
    let assignment = objects
        .assign_policy(&grant, PolicySubject(clip), None, saved_policy.version)
        .await
        .unwrap();
    let reference = ObjectRef {
        object: saved.2.unwrap().into(),
        content: Content {
            bytes: 5,
            sha256: Sha256::digest(b"exact").into(),
        },
    };
    let transfer = TransferRequest {
        id: Uuid::new_v4().into(),
        reference,
        assignment,
        finalized_at: UNIX_EPOCH,
    };
    objects
        .reserve_transfer(&grant, transfer, UNIX_EPOCH + age)
        .await
        .unwrap();
    objects.copy_transfer(&grant, transfer).await.unwrap();
    assert_eq!(read(pool, &storage, clip).await, b"exact");
    objects.switch_transfer(&grant, transfer).await.unwrap();
    std::fs::rename(disk.dir.path().join("media"), disk.dir.path().join("away")).unwrap();
    assert_eq!(prior.next().await.unwrap().unwrap(), b"xac");
    drop(prior);
    drop(storage);
    drop(registry);
    let registry = disk.connect_without_enrollment(4096).await;
    let restarted = ClipStorage::new(install.lineage, install.initial, |access| {
        Arc::new(registry.owned_objects(access))
    });
    assert_eq!(saved.0, revision);
    assert_eq!(link(pool, clip).await, saved);
    assert_eq!(read(pool, &restarted, clip).await, b"exact");
}
