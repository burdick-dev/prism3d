use std::sync::Arc;

use prism3d_contracts::storage::objects_v1::StorageError;
use prism3d_contracts::storage::warnings_v1::{Threshold, WarningSample, WarningState};
use prism3d_storage::registry::CapacityEdit::{QuotaBytes, Warning};

use super::capacity::empty;
use super::*;

#[tokio::test]
async fn lowering_a_quota_blocks_only_new_charges_and_clearing_restores_the_deployment_limit() {
    on_both_engines(async |fixture| {
        let (issuer, host) = bind_host();
        let caller = host.sign_in(&issuer);
        let registry = fixture
            .connect()
            .await
            .with_local_quota(ROOT, 8192)
            .unwrap();
        let admin = registry.admin(&host);
        let location = registry.register(ROOT, "Projects").await.unwrap();
        let id = location.id;
        let (grant, access) = bind_owner(Uuid::new_v4().into());
        let objects = registry.objects(access);
        let first = empty(id);
        objects.reserve(&grant, first).await.unwrap();
        let revision = admin
            .edit_capacity(&caller, id, location.revision, QuotaBytes(Some(1)))
            .await
            .unwrap();
        assert_eq!(
            objects.reserve(&grant, first).await,
            Ok(WriteStatus::Reserved)
        );
        let next = empty(id);
        assert_eq!(
            objects.reserve(&grant, next).await,
            Err(StorageError::Capacity)
        );
        assert_eq!(
            objects.write_status(&grant, next.id).await,
            Err(StorageError::Missing)
        );
        let full = admin.capacity(&caller, id).await.unwrap();
        assert_eq!(full.quota_bytes, Some(1));
        assert_eq!(full.deployment_limit_bytes, Some(8192));
        assert_eq!((full.charged_bytes, full.available_bytes()), (4096, 0));
        admin
            .edit_capacity(&caller, id, revision, QuotaBytes(None))
            .await
            .unwrap();
        assert_eq!(
            admin.capacity(&caller, id).await.unwrap().quota_bytes,
            Some(8192)
        );
        assert_eq!(
            objects.reserve(&grant, next).await,
            Ok(WriteStatus::Reserved)
        );
        assert_eq!(
            objects.reserve(&grant, empty(id)).await,
            Err(StorageError::Capacity)
        );
    })
    .await;
}

#[tokio::test]
async fn both_warning_units_include_equality_and_survive_restart_without_double_counting_pending() {
    on_both_engines(async |fixture| {
        let (issuer, host) = bind_host();
        let caller = host.sign_in(&issuer);
        let registry = Arc::new(fixture.connect().await);
        let admin = registry.admin(&host);
        let location = registry.register(ROOT, "Local").await.unwrap();
        let id = location.id;
        let source = registry.warning_source();
        assert_eq!(source.destinations().await.unwrap(), [id]);
        assert_eq!(
            source.sample(id).await,
            Ok(WarningSample {
                threshold: Threshold::Off,
                state: WarningState::Disabled
            })
        );
        let (grant, access) = bind_owner(Uuid::new_v4().into());
        let objects = registry.objects(access);
        let mut intent = empty(id);
        intent.content.bytes = 8192;
        objects.reserve(&grant, intent).await.unwrap();
        let mut revision = location.revision;
        for threshold in [
            Threshold::RemainingPercent(20),
            Threshold::RemainingBytes(2048),
        ] {
            revision = admin
                .edit_capacity(&caller, id, revision, QuotaBytes(Some(10_241)))
                .await
                .unwrap();
            revision = admin
                .edit_capacity(&caller, id, revision, Warning(threshold))
                .await
                .unwrap();
            assert_eq!(
                source.sample(id).await.unwrap().state,
                WarningState::AboveThreshold
            );
            revision = admin
                .edit_capacity(&caller, id, revision, QuotaBytes(Some(10_240)))
                .await
                .unwrap();
            let reopened = Arc::new(fixture.connect().await);
            let report = reopened
                .admin(&host)
                .capacity_settings(&caller, id)
                .await
                .unwrap();
            assert_eq!(report.revision, revision);
            assert_eq!(report.admin_quota_bytes, Some(10_240));
            let expected = WarningSample {
                threshold,
                state: WarningState::Low,
            };
            assert_eq!(report.warning(), Ok(expected));
            assert_eq!(reopened.warning_source().sample(id).await, Ok(expected));
        }
        admin
            .edit_capacity(&caller, id, revision, Warning(Threshold::Off))
            .await
            .unwrap();
        assert_eq!(
            source.sample(id).await.unwrap().state,
            WarningState::Disabled
        );
        assert_eq!(
            admin.capacity(&caller, id).await.unwrap().available_bytes(),
            2048
        );
    })
    .await;
}

#[tokio::test]
async fn invalid_or_unauthorized_changes_cannot_replace_a_saved_limit() {
    on_both_engines(async |fixture| {
        let (issuer, host) = bind_host();
        let caller = host.sign_in(&issuer);
        let member = issuer.issue(Evidence::Member);
        let registry = fixture
            .connect()
            .await
            .with_local_quota(ROOT, 8192)
            .unwrap();
        let admin = registry.admin(&host);
        let location = registry.register(ROOT, "Local").await.unwrap();
        let id = location.id;
        let revision = location.revision;
        assert_eq!(
            admin.capacity_settings(&member, id).await,
            Err(AdminError::Forbidden)
        );
        assert_eq!(
            admin
                .edit_capacity(&member, id, revision, QuotaBytes(Some(0)))
                .await,
            Err(AdminError::Forbidden)
        );
        for edit in [
            QuotaBytes(Some(0)),
            QuotaBytes(Some(8193)),
            Warning(Threshold::RemainingPercent(0)),
            Warning(Threshold::RemainingPercent(101)),
            Warning(Threshold::RemainingBytes(u64::MAX)),
        ] {
            assert_eq!(
                admin.edit_capacity(&caller, id, revision, edit).await,
                Err(AdminError::InvalidLimit)
            );
        }
        let saved = admin.capacity_settings(&caller, id).await.unwrap();
        assert_eq!(saved.revision, revision);
        assert_eq!(saved.admin_quota_bytes, None);
        assert_eq!(saved.threshold, Threshold::Off);
    })
    .await;
}

#[tokio::test]
async fn a_percentage_needs_a_positive_limit_and_an_outage_is_not_zero_space() {
    on_both_engines(async |fixture| {
        let (issuer, host) = bind_host();
        let caller = host.sign_in(&issuer);
        let registry = Arc::new(fixture.connect().await);
        let admin = registry.admin(&host);
        let location = registry.register(ROOT, "Mount").await.unwrap();
        let id = location.id;
        let percent = Warning(Threshold::RemainingPercent(20));
        assert_eq!(
            admin
                .edit_capacity(&caller, id, location.revision, percent)
                .await,
            Err(AdminError::InvalidLimit)
        );
        assert_eq!(
            admin
                .edit_capacity(&caller, id, location.revision, QuotaBytes(Some(u64::MAX)))
                .await,
            Err(AdminError::InvalidLimit)
        );
        let threshold = Threshold::RemainingBytes(0);
        let revision = admin
            .edit_capacity(&caller, id, location.revision, Warning(threshold))
            .await
            .unwrap();
        let source = registry.warning_source();
        let mount = fixture.path(ROOT);
        let offline = mount.with_extension("offline");
        fs::rename(&mount, &offline).await.unwrap();
        let report = admin.capacity_settings(&caller, id).await.unwrap();
        assert_eq!(report.capacity, Err(StorageError::Unavailable));
        assert_eq!(
            source.sample(id).await,
            Ok(WarningSample {
                threshold,
                state: WarningState::Unavailable
            })
        );
        fs::rename(offline, mount).await.unwrap();
        assert_eq!(
            source.sample(id).await.unwrap().state,
            WarningState::AboveThreshold
        );
        let revision = admin
            .edit_capacity(&caller, id, revision, QuotaBytes(Some(4096)))
            .await
            .unwrap();
        let revision = admin
            .edit_capacity(&caller, id, revision, percent)
            .await
            .unwrap();
        assert_eq!(
            admin
                .edit_capacity(&caller, id, revision, QuotaBytes(None))
                .await,
            Err(AdminError::InvalidLimit)
        );
    })
    .await;
}

#[tokio::test]
async fn losing_a_deployment_limit_never_converts_a_percentage_to_a_disk_percentage() {
    on_both_engines(async |fixture| {
        let (issuer, host) = bind_host();
        let caller = host.sign_in(&issuer);
        let registry = fixture
            .connect()
            .await
            .with_local_quota(ROOT, 8192)
            .unwrap();
        let location = registry.register(ROOT, "Local").await.unwrap();
        let threshold = Threshold::RemainingPercent(50);
        registry
            .admin(&host)
            .edit_capacity(&caller, location.id, location.revision, Warning(threshold))
            .await
            .unwrap();
        drop(registry);
        let restarted = Arc::new(fixture.connect().await);
        let source = restarted.warning_source();
        assert_eq!(
            source.sample(location.id).await,
            Ok(WarningSample {
                threshold,
                state: WarningState::NoLimit,
            })
        );
        assert_eq!(
            source.sample(Uuid::nil().into()).await,
            Err(StorageError::Missing)
        );
    })
    .await;
}

#[tokio::test]
async fn only_one_concurrent_editor_can_replace_a_revision() {
    on_both_engines(async |fixture| {
        let (issuer, host) = bind_host();
        let caller = host.sign_in(&issuer);
        let registry = fixture.connect().await;
        let admin = registry.admin(&host);
        let location = registry.register(ROOT, "Local").await.unwrap();
        let id = location.id;
        let edit =
            |bytes| admin.edit_capacity(&caller, id, location.revision, QuotaBytes(Some(bytes)));
        let saved = match tokio::join!(edit(4096), edit(8192)) {
            (Ok(revision), Err(AdminError::Conflict)) => (revision, 4096),
            (Err(AdminError::Conflict), Ok(revision)) => (revision, 8192),
            results => panic!("unexpected simultaneous edits: {results:?}"),
        };
        let report = admin.capacity_settings(&caller, id).await.unwrap();
        assert_eq!(report.revision, saved.0);
        assert_eq!(report.admin_quota_bytes, Some(saved.1));
        assert_eq!(
            admin
                .edit_capacity(&caller, id, location.revision, Warning(Threshold::Off))
                .await,
            Err(AdminError::Conflict)
        );
    })
    .await;
}
