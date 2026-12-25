use std::fs;

use prism3d_contracts::storage::objects_v1::{
    ManagedObjects, StorageError, WriteStatus, bind_owner,
};
use tokio::sync::oneshot;
use uuid::Uuid;

use super::{BYTES, NeverRead, Pause, Paused, ROOT, Slice, candidates, on_both_engines, request};

#[tokio::test]
async fn concurrent_abandonment_and_a_lost_reply_return_only_one_unused_reservation() {
    on_both_engines(async |fixture| {
        let owner = Uuid::new_v4().into();
        let registry = fixture
            .connect()
            .await
            .with_local_quota(ROOT, 8192)
            .unwrap();
        let location = registry.register(ROOT, "Local").await.unwrap().id;
        let (grant, access) = bind_owner(owner);
        let objects = registry.objects(access);
        let unused = request(location, BYTES);
        let kept = request(location, b"other work");
        objects.reserve(&grant, unused).await.unwrap();
        objects.reserve(&grant, kept).await.unwrap();
        let (first, second) = tokio::join!(
            objects.abandon(&grant, unused.id),
            objects.abandon(&grant, unused.id),
        );
        assert_eq!((first, second), (Ok(()), Ok(())));
        drop(registry);

        let restarted = fixture
            .connect()
            .await
            .with_local_quota(ROOT, 8192)
            .unwrap();
        let (fresh, access) = bind_owner(owner);
        let objects = restarted.objects(access);
        objects.abandon(&fresh, unused.id).await.unwrap();
        assert_eq!(
            objects.reserve(&fresh, unused).await,
            Ok(WriteStatus::Abandoned)
        );
        assert_eq!(
            objects.stage(&fresh, unused.id, &mut NeverRead).await,
            Err(StorageError::Conflict)
        );
        let (peer, access) = bind_owner(Uuid::new_v4().into());
        let other = restarted.objects(access);
        assert_eq!(
            other.reserve(&peer, unused).await,
            Ok(WriteStatus::Reserved)
        );
        assert_eq!(
            other.reserve(&peer, request(location, BYTES)).await,
            Err(StorageError::Capacity)
        );
        assert_eq!(
            objects.write_status(&fresh, kept.id).await,
            Ok(WriteStatus::Reserved)
        );
    })
    .await;
}

#[tokio::test]
async fn an_abandoned_stage_returns_capacity_only_after_confirmed_discard() {
    on_both_engines(async |fixture| {
        let registry = fixture
            .connect()
            .await
            .with_local_quota(ROOT, 4096)
            .unwrap();
        let location = registry.register(ROOT, "Local").await.unwrap().id;
        let (grant, access) = bind_owner(Uuid::new_v4().into());
        let objects = registry.objects(access);
        let intent = request(location, BYTES);
        let replacement = request(location, BYTES);
        objects.reserve(&grant, intent).await.unwrap();
        let (entered, ready) = oneshot::channel();
        let (resume, until) = oneshot::channel();
        let mut source = Paused {
            bytes: Slice(b"prefix"),
            pause: Some(Pause(entered, until)),
        };
        let abandon = async {
            ready.await.unwrap();
            objects.abandon(&grant, intent.id).await.unwrap();
            assert_eq!(
                objects.reserve(&grant, replacement).await,
                Err(StorageError::Capacity)
            );
            resume.send(Err(StorageError::Unavailable)).unwrap();
        };
        let (stage, ()) = tokio::join!(objects.stage(&grant, intent.id, &mut source), abandon);
        assert_eq!(stage, Err(StorageError::Uncertain));
        assert!(candidates(fixture.path(ROOT)).is_empty());
        assert_eq!(
            objects.write_status(&grant, intent.id).await,
            Ok(WriteStatus::Abandoned)
        );
        assert_eq!(
            objects.reserve(&grant, replacement).await,
            Ok(WriteStatus::Reserved)
        );
    })
    .await;
}

#[tokio::test]
async fn abandonment_fences_late_staging_without_assuming_the_io_stopped() {
    on_both_engines(async |fixture| {
        let registry = fixture
            .connect()
            .await
            .with_local_quota(ROOT, 4096)
            .unwrap();
        let location = registry.register(ROOT, "Local").await.unwrap().id;
        let owner = Uuid::new_v4().into();
        let (grant, access) = bind_owner(owner);
        let (reminted, _) = bind_owner(owner);
        let objects: &dyn ManagedObjects = &registry.objects(access);
        let intent = request(location, BYTES);
        assert_eq!(
            objects.abandon(&reminted, intent.id).await,
            Err(StorageError::Forbidden)
        );
        assert_eq!(
            objects.abandon(&grant, intent.id).await,
            Err(StorageError::Missing)
        );
        objects.reserve(&grant, intent).await.unwrap();
        let (entered, ready) = oneshot::channel();
        let (resume, until) = oneshot::channel();
        let mut stream = Paused {
            bytes: Slice(BYTES),
            pause: Some(Pause(entered, until)),
        };
        let abandon = async {
            ready.await.unwrap();
            objects.abandon(&grant, intent.id).await.unwrap();
            resume.send(Ok(())).unwrap();
        };
        let (stage, ()) = tokio::join!(objects.stage(&grant, intent.id, &mut stream), abandon);
        assert_eq!(stage, Err(StorageError::Uncertain));
        assert_eq!(
            objects.reserve(&grant, intent).await.unwrap(),
            WriteStatus::Abandoned
        );
        assert_eq!(
            objects.stage(&grant, intent.id, &mut NeverRead).await,
            Err(StorageError::Conflict)
        );
        assert_eq!(
            objects.verify(&grant, intent.id).await,
            Err(StorageError::Conflict)
        );
        assert_eq!(
            objects.publish(&grant, intent.id).await,
            Err(StorageError::Conflict)
        );
        assert_eq!(fs::read(&candidates(fixture.path(ROOT))[0]).unwrap(), BYTES);

        drop(registry);
        let restarted = fixture
            .connect()
            .await
            .with_local_quota(ROOT, 4096)
            .unwrap();
        let (fresh, access) = bind_owner(owner);
        let objects = restarted.objects(access);
        objects.abandon(&fresh, intent.id).await.unwrap();
        assert_eq!(
            objects.write_status(&fresh, intent.id).await.unwrap(),
            WriteStatus::Abandoned
        );
        assert_eq!(
            objects.reserve(&fresh, request(location, BYTES)).await,
            Err(StorageError::Capacity)
        );
    })
    .await;
}

#[tokio::test]
async fn competing_publication_and_abandonment_cannot_both_commit() {
    on_both_engines(async |fixture| {
        let registry = fixture.connect().await;
        let other = fixture.connect().await;
        let location = registry.register(ROOT, "Local").await.unwrap().id;
        let owner = Uuid::new_v4().into();
        let (grant, access) = bind_owner(owner);
        let (second_grant, second_access) = bind_owner(owner);
        let objects = registry.objects(access);
        let second = other.objects(second_access);
        let intent = request(location, BYTES);
        objects.reserve(&grant, intent).await.unwrap();
        objects
            .stage(&grant, intent.id, &mut Slice(BYTES))
            .await
            .unwrap();
        objects.verify(&grant, intent.id).await.unwrap();
        let (publication, abandonment) = tokio::join!(
            objects.publish(&grant, intent.id),
            second.abandon(&second_grant, intent.id)
        );
        let expected = match (publication, abandonment) {
            (Ok(reference), Err(StorageError::Conflict)) => WriteStatus::Published(reference),
            (Err(StorageError::Conflict), Ok(())) => WriteStatus::Abandoned,
            other => panic!("only one terminal decision can win: {other:?}"),
        };
        assert_eq!(
            objects.write_status(&grant, intent.id).await.unwrap(),
            expected
        );
        assert_eq!(candidates(fixture.path(ROOT)).len(), 1);
    })
    .await;
}
