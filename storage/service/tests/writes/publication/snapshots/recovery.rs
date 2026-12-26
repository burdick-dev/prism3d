use prism3d_contracts::snapshots_v1::ManagedVersion;
use sqlx::SqlitePool;

use super::*;

#[tokio::test]
async fn a_release_winning_the_race_with_verification_fences_late_readiness() {
    let temp = tempfile::tempdir().unwrap();
    let pool = SqlitePool::connect("sqlite::memory:").await.unwrap();
    let roots = [(ROOT.to_owned(), temp.path().canonicalize().unwrap())].into();
    let registry = Arc::new(LocalRegistry::sqlite(pool.clone(), roots).await.unwrap());
    let location = registry.register(ROOT, "Local").await.unwrap().id;
    let owner = Uuid::new_v4().into();
    let (grant, access) = bind_owner(owner);
    let objects = registry.objects(access);
    let reference = published(&objects, &grant, request(location, BYTES), BYTES)
        .await
        .reference;
    let host = Handoff::start(&registry).await;
    let pin = ObjectPin {
        version: ManagedVersion { owner, reference },
        location,
    };
    // Interrupt exactly at the readiness boundary, after verification, not
    // with a timing assumption about how long hashing a file takes.
    sqlx::query(
        "create trigger release_first before update of state on storage_snapshot_sets
        when new.state = 2 begin
        update storage_snapshot_sets set state = 3 where id = old.id;
        delete from storage_snapshot_pins where snapshot_id = old.id;
        select raise(ignore); end",
    )
    .execute(&pool)
    .await
    .unwrap();
    assert_eq!(
        host.pin(owner, &[reference]).await,
        Err(SnapshotError::Released)
    );
    assert_eq!(host.open(pin).await.err(), Some(SnapshotError::Released));
    assert_eq!(
        host.pin(owner, &[reference]).await,
        Err(SnapshotError::Released)
    );
    host.release().await.unwrap();
    let mut reader = objects
        .open_range(&grant, reference, range(0, 3))
        .await
        .unwrap();
    assert_eq!(drain(&mut *reader).await, b"one");
}

#[tokio::test]
async fn reconciliation_never_repairs_an_incomplete_inventory_using_the_live_catalog() {
    let temp = tempfile::tempdir().unwrap();
    let pool = SqlitePool::connect("sqlite::memory:").await.unwrap();
    let roots = [(ROOT.to_owned(), temp.path().canonicalize().unwrap())].into();
    let registry = Arc::new(LocalRegistry::sqlite(pool.clone(), roots).await.unwrap());
    let location = registry.register(ROOT, "Local").await.unwrap().id;
    let owner = Uuid::new_v4().into();
    let (grant, access) = bind_owner(owner);
    let objects = registry.objects(access);
    let reference = published(&objects, &grant, request(location, BYTES), BYTES)
        .await
        .reference;
    let host = Handoff::start(&registry).await;
    let receipt = host.pin(owner, &[reference]).await.unwrap();
    let host = host.restart(&registry);
    sqlx::query("delete from storage_snapshot_pins")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        host.pin(owner, &[reference]).await,
        Err(SnapshotError::Uncertain)
    );
    assert_eq!(
        host.open(receipt.objects[0]).await.err(),
        Some(SnapshotError::Missing)
    );
    sqlx::query("delete from storage_snapshot_sets")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        host.pin(owner, &[reference]).await,
        Err(SnapshotError::Uncertain)
    );
    assert_eq!(host.release().await, Err(SnapshotError::Missing));
}

#[tokio::test]
async fn a_missing_version_never_yields_a_partial_set_or_allows_reselection() {
    on_both_engines(async |fixture| {
        let registry = Arc::new(fixture.connect().await);
        let location = registry.register(ROOT, "Local").await.unwrap().id;
        let owner = Uuid::new_v4().into();
        let (grant, access) = bind_owner(owner);
        let objects = registry.objects(access);
        let original = published(&objects, &grant, request(location, BYTES), BYTES).await;
        let reference = original.reference;
        let missing = ObjectRef {
            object: Uuid::max().into(),
            ..reference
        };
        let pin = ObjectPin {
            version: ManagedVersion { owner, reference },
            location,
        };
        let host = Handoff::start(&registry).await;
        let selection = [reference, missing];
        assert_eq!(
            host.pin(owner, &selection).await,
            Err(SnapshotError::Unverified)
        );
        assert_eq!(host.open(pin).await.err(), Some(SnapshotError::NotReady));
        assert_eq!(
            host.pin(owner, &[reference]).await,
            Err(SnapshotError::Conflict)
        );
        assert_eq!(
            host.pin(owner, &selection).await,
            Err(SnapshotError::Uncertain)
        );
        let foreign = Handoff::start(&registry).await;
        assert_eq!(
            foreign.pin(Uuid::new_v4().into(), &[reference]).await,
            Err(SnapshotError::Unverified)
        );
        let release = release(reference);
        objects.release(&grant, release).await.unwrap();
        let target = ReclaimTarget {
            lineage: registry.installation().await.unwrap().lineage,
            owner,
            location,
            write: original.request.id,
            release,
        };
        let restarted = fixture
            .connect()
            .await
            .with_reclaim_coordinator(Box::new(Coordinator(Arc::new(Mutex::new(target)))));
        let (grant, access) = bind_owner(owner);
        // The first insert was rolled back with the failed second one.
        restarted
            .objects(access)
            .reclaim_local(&grant, release)
            .await
            .unwrap();
        host.release().await.unwrap();
        foreign.release().await.unwrap();
        assert_eq!(
            host.pin(owner, &selection).await,
            Err(SnapshotError::Released)
        );
    })
    .await;
}

#[tokio::test]
async fn failed_verification_stays_protected_but_cannot_become_ready_after_restart() {
    on_both_engines(async |fixture| {
        let registry = Arc::new(fixture.connect().await);
        let location = registry.register(ROOT, "Local").await.unwrap().id;
        let owner = Uuid::new_v4().into();
        let (grant, access) = bind_owner(owner);
        let objects = registry.objects(access);
        let original = published(&objects, &grant, request(location, BYTES), BYTES).await;
        let reference = original.reference;
        let pin = ObjectPin {
            version: ManagedVersion { owner, reference },
            location,
        };
        let host = Handoff::start(&registry).await;
        let root = fixture.path(ROOT);
        let offline = root.with_extension("offline");
        fs::rename(root, &offline).unwrap();
        assert_eq!(
            host.pin(owner, &[reference]).await,
            Err(SnapshotError::Storage(StorageError::Unavailable))
        );
        fs::rename(offline, root).unwrap();
        assert_eq!(host.open(pin).await.err(), Some(SnapshotError::NotReady));
        let release = release(reference);
        objects.release(&grant, release).await.unwrap();
        let target = ReclaimTarget {
            lineage: registry.installation().await.unwrap().lineage,
            owner,
            location,
            write: original.request.id,
            release,
        };
        let restarted = Arc::new(
            fixture
                .connect()
                .await
                .with_reclaim_coordinator(Box::new(Coordinator(Arc::new(Mutex::new(target))))),
        );
        let host = host.restart(&restarted);
        assert_eq!(
            host.pin(owner, &[reference]).await,
            Err(SnapshotError::NotReady)
        );
        let (grant, access) = bind_owner(owner);
        let objects = restarted.objects(access);
        assert_eq!(
            objects.reclaim_local(&grant, release).await,
            Err(StorageError::Uncertain)
        );
        host.release().await.unwrap();
        objects.reclaim_local(&grant, release).await.unwrap();
        assert!(candidates(root).is_empty());
    })
    .await;
}

#[tokio::test]
async fn interrupted_release_commits_neither_the_tombstone_nor_a_partial_unpin() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().canonicalize().unwrap();
    let pool = SqlitePool::connect("sqlite::memory:").await.unwrap();
    let connect = async || {
        let roots = [(ROOT.to_owned(), path.clone())].into();
        Arc::new(LocalRegistry::sqlite(pool.clone(), roots).await.unwrap())
    };
    let registry = connect().await;
    let location = registry.register(ROOT, "Local").await.unwrap().id;
    let owner = Uuid::new_v4().into();
    let (grant, access) = bind_owner(owner);
    let objects = registry.objects(access);
    let reference = published(&objects, &grant, request(location, BYTES), BYTES)
        .await
        .reference;
    let host = Handoff::start(&registry).await;
    let receipt = host.pin(owner, &[reference]).await.unwrap();
    sqlx::query(
        "create trigger stop before delete on storage_snapshot_pins
                 begin select raise(abort, 'interrupted'); end",
    )
    .execute(&pool)
    .await
    .unwrap();
    assert_eq!(host.release().await, Err(SnapshotError::Uncertain));
    sqlx::query("drop trigger stop")
        .execute(&pool)
        .await
        .unwrap();
    let host = host.restart(&connect().await);
    assert_eq!(host.pin(owner, &[reference]).await, Ok(receipt.clone()));
    let pin = receipt.objects[0];
    let mut reader = host.open(pin).await.unwrap();
    let (one, two) = tokio::join!(host.release(), host.release());
    assert_eq!((one, two), (Ok(()), Ok(())));
    assert_eq!(host.open(pin).await.err(), Some(SnapshotError::Released));
    assert_eq!(contents(&mut *reader).await, BYTES);
}
