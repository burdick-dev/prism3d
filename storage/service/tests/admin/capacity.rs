use std::sync::Arc;

use prism3d_contracts::storage::objects_v1::{
    ByteStream, LocationId, Operation, ReleaseRequest, StorageError,
};
use sha2::{Digest, Sha256};

use super::*;

pub(super) fn empty(location: LocationId) -> WriteRequest {
    WriteRequest {
        id: Uuid::new_v4().into(),
        location,
        content: Content {
            bytes: 0,
            sha256: Sha256::digest([]).into(),
        },
    }
}

pub(super) struct Empty;

impl ByteStream for Empty {
    fn read<'a>(&'a mut self, _: &'a mut [u8]) -> Operation<'a, usize> {
        Box::pin(ready(Ok(0)))
    }
}

#[tokio::test]
async fn a_complete_stage_leaves_pending_space_but_release_does_not_refund_the_quota() {
    on_both_engines(async |fixture| {
        let (issuer, host) = bind_host();
        let caller = host.sign_in(&issuer);
        let registry = Arc::new(
            fixture
                .connect()
                .await
                .with_local_quota(ROOT, 4096)
                .unwrap(),
        );
        let location = registry.register(ROOT, "Library").await.unwrap();
        let id = location.id;
        let admin = registry.admin(&host);
        let (grant, access) = bind_owner(Uuid::new_v4().into());
        let objects = registry.objects(access);
        let intent = empty(id);
        objects.reserve(&grant, intent).await.unwrap();
        assert_eq!(
            objects.reserve(&grant, intent).await,
            Ok(WriteStatus::Reserved)
        );
        let before = admin.capacity(&caller, id).await.unwrap();
        assert_eq!(before.quota_bytes, Some(4096));
        assert_eq!((before.charged_bytes, before.pending_bytes), (4096, 4096));
        assert_eq!(before.available_bytes(), 0);
        let disk = before.local.unwrap();
        assert_eq!(disk.headroom_bytes, 64 * 1024 * 1024);
        assert_eq!(disk.volume_pending_bytes, 4096);

        objects.stage(&grant, intent.id, &mut Empty).await.unwrap();
        let staged = admin.capacity(&caller, id).await.unwrap();
        assert_eq!(staged.pending_bytes, 0);
        assert_eq!(staged.local.unwrap().volume_pending_bytes, 0);
        objects.verify(&grant, intent.id).await.unwrap();
        let reference = objects.publish(&grant, intent.id).await.unwrap();
        objects
            .release(
                &grant,
                ReleaseRequest {
                    id: Uuid::new_v4().into(),
                    reference,
                },
            )
            .await
            .unwrap();
        let after = admin.capacity(&caller, id).await.unwrap();
        assert_eq!((after.charged_bytes, after.pending_bytes), (4096, 0));
        // Lack of write capacity must not hide the destination.
        assert_eq!(registry.locations().enrolled().await.unwrap(), [location]);
        objects.check_location(&grant, id).await.unwrap();
        assert_eq!(
            objects.reserve(&grant, empty(id)).await,
            Err(StorageError::Capacity)
        );
    })
    .await;
}

#[tokio::test]
async fn a_full_location_only_shares_its_pending_disk_space_not_its_quota() {
    on_both_engines(async |fixture| {
        let (issuer, host) = bind_host();
        let caller = host.sign_in(&issuer);
        let registry = fixture
            .connect()
            .await
            .with_local_quota(ROOT, 4096)
            .unwrap();
        let primary = registry.register(ROOT, "Library").await.unwrap().id;
        let secondary = registry.register(OTHER, "Other").await.unwrap().id;
        let (grant, access) = bind_owner(Uuid::new_v4().into());
        let objects = registry.objects(access);
        objects.reserve(&grant, empty(primary)).await.unwrap();

        let (peer, access) = bind_owner(Uuid::new_v4().into());
        let other = registry.objects(access);
        let rejected = empty(primary);
        assert_eq!(
            other.reserve(&peer, rejected).await,
            Err(StorageError::Capacity)
        );
        assert_eq!(
            other.write_status(&peer, rejected.id).await,
            Err(StorageError::Missing)
        );
        other.reserve(&peer, empty(secondary)).await.unwrap();
        drop(registry);

        let restarted = fixture
            .connect()
            .await
            .with_local_quota(ROOT, 2048)
            .unwrap();
        let admin = restarted.admin(&host);
        let full = admin.capacity(&caller, primary).await.unwrap();
        assert_eq!(full.available_bytes(), 0);
        assert_eq!(full.charged_bytes, 4096);
        let shared = admin.capacity(&caller, secondary).await.unwrap();
        assert_eq!(shared.quota_bytes, None);
        assert_eq!(shared.pending_bytes, 4096);
        let disk = shared.local.as_ref().unwrap();
        assert_eq!(disk.volume_pending_bytes, 8192);
        assert_eq!(
            shared.available_bytes(),
            disk.free_bytes - 64 * 1024 * 1024 - 8192
        );

        // An absent mount does not prove that its reservation is independent.
        let path = fixture.path(ROOT);
        fs::rename(path, path.with_extension("offline"))
            .await
            .unwrap();
        assert_eq!(
            admin.capacity(&caller, primary).await,
            Err(AdminError::Storage(StorageError::Unavailable))
        );
        let uncertain = admin.capacity(&caller, secondary).await.unwrap();
        assert_eq!(uncertain.local.unwrap().volume_pending_bytes, 8192);
    })
    .await;
}
