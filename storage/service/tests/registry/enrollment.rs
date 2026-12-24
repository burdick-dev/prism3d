use std::fs;
use std::sync::Arc;

use prism3d_contracts::storage::objects_v1::{
    Content, ManagedObjects, StorageError, WriteRequest, WriteStatus, bind_owner,
};
use prism3d_storage::registry::RegistryError;
use uuid::Uuid;

use super::{MARKER, OTHER, ROOT, marker, on_both_engines};

#[tokio::test]
async fn independent_registry_handles_share_persistent_bootstrap_ids() {
    on_both_engines(async |fixture| {
        let first = fixture.connect().await;
        let second = fixture.connect().await;
        let (left, right) = tokio::join!(first.installation(), second.installation());
        let installation = left.unwrap();
        assert_eq!(right.unwrap(), installation);
        assert!(matches!(
            first.location(installation.initial).await,
            Err(RegistryError::Missing)
        ));
        let location = first
            .initialize_fresh_local(installation.initial, ROOT, "Local")
            .await
            .unwrap();
        drop((first, second));
        let reopened = fixture.connect().await;
        assert_eq!(reopened.installation().await.unwrap(), installation);
        assert_eq!(
            reopened.location(installation.initial).await.unwrap(),
            location
        );
    })
    .await;
}

#[tokio::test]
async fn fresh_bootstrap_reopens_only_its_saved_root_without_initializing_a_replacement() {
    on_both_engines(async |fixture| {
        let id = Uuid::from_u128(100).into();
        let registry = fixture.connect().await;
        fs::write(fixture.path(OTHER).join(".prism3d-projects"), "old marker").unwrap();
        assert!(matches!(
            registry.initialize_fresh_local(id, OTHER, "Local").await,
            Err(RegistryError::Conflict)
        ));
        assert_eq!(fixture.path(OTHER).read_dir().unwrap().count(), 1);
        let first = registry
            .initialize_fresh_local(id, ROOT, "Local")
            .await
            .unwrap();
        let original = marker(fixture.path(ROOT));
        let renamed = registry
            .rename(id, first.revision, "Renamed")
            .await
            .unwrap();
        drop(registry);
        let restarted = fixture.connect().await;
        assert_eq!(
            restarted
                .initialize_fresh_local(id, ROOT, "Local")
                .await
                .unwrap(),
            renamed
        );
        assert_eq!(marker(fixture.path(ROOT)), original);
        assert!(matches!(
            restarted.initialize_fresh_local(id, ROOT, "Renamed").await,
            Err(RegistryError::Conflict)
        ));
        fs::remove_file(fixture.path(ROOT).join(MARKER)).unwrap();
        assert!(matches!(
            restarted.initialize_fresh_local(id, ROOT, "Local").await,
            Err(RegistryError::WrongRoot(_))
        ));
        assert_eq!(fixture.path(ROOT).read_dir().unwrap().count(), 0);
    })
    .await;
}

#[tokio::test]
async fn the_owned_port_can_allocate_only_with_the_exact_grant() {
    on_both_engines(async |fixture| {
        let registry = Arc::new(fixture.connect().await);
        let location = registry.register(ROOT, "Local").await.unwrap().id;
        let owner = Uuid::from_u128(400).into();
        let (grant, access) = bind_owner(owner);
        let (reminted, _) = bind_owner(owner);
        let objects: Arc<dyn ManagedObjects> = Arc::new(registry.owned_objects(access));
        drop(registry);
        let request = WriteRequest {
            id: Uuid::from_u128(500).into(),
            location,
            content: Content {
                bytes: 10,
                sha256: [1; 32],
            },
        };
        assert_eq!(
            objects.reserve(&reminted, request).await,
            Err(StorageError::Forbidden)
        );
        assert_eq!(
            objects.reserve(&grant, request).await,
            Ok(WriteStatus::Reserved)
        );
    })
    .await;
}
