use super::*;

#[tokio::test]
async fn admin_totals_track_the_switch_not_copy_completion_and_include_admitted_readers() {
    on_both_engines(async |fixture| {
        let registry = Arc::new(single_slot(&fixture).await);
        let case = prepared(&registry).await;
        let (grant, access) = bind_owner(case.owner);
        let objects = registry.objects(access);
        let reader = objects
            .open_range(&grant, case.transfer.reference, range(4, 5))
            .await
            .unwrap();
        let (issuer, audience) = bind_caller_audience();
        let caller = issuer.issue(ProfileId::from(Uuid::new_v4()));
        let identity = Host(audience);
        let locations = registry.locations();
        let counts = async || {
            let report = prism3d_storage::registry::settings::read(&locations, &identity, &caller)
                .await
                .unwrap();
            serde_json::to_value(report).unwrap()["transfers"].clone()
        };
        assert_eq!(
            counts().await,
            serde_json::json!({"readers":1,"pending":1,"switched":0})
        );
        objects
            .switch_transfer(&grant, case.transfer)
            .await
            .unwrap();
        assert_eq!(
            counts().await,
            serde_json::json!({"readers":1,"pending":0,"switched":1})
        );
        drop(reader);
        assert_eq!(counts().await["readers"], 0);
    })
    .await;
}

async fn prepared(registry: &LocalRegistry) -> CopyCase {
    let case = setup(registry).await;
    let (grant, access) = bind_owner(case.owner);
    let objects = registry.objects(access);
    objects
        .reserve_transfer(&grant, case.transfer, UNIX_EPOCH + AGE)
        .await
        .unwrap();
    objects.copy_transfer(&grant, case.transfer).await.unwrap();
    case
}

#[tokio::test]
async fn an_interrupted_switch_retries_the_same_verified_copy_after_restart() {
    let temp = tempfile::tempdir().unwrap();
    let pool = SqlitePool::connect("sqlite::memory:").await.unwrap();
    let registry = sqlite(&temp, &pool).await;
    let case = prepared(&registry).await;
    let copy = case.transfer;
    let (grant, access) = bind_owner(case.owner);
    let objects = registry.objects(access);
    sqlx::query(
        "create trigger interrupt after update of backing_object_id on storage_writes
         begin select raise(abort, 'interrupted'); end",
    )
    .execute(&pool)
    .await
    .unwrap();
    assert_eq!(
        objects.switch_transfer(&grant, copy).await,
        Err(StorageError::Uncertain)
    );
    drop(registry);
    sqlx::query("drop trigger interrupt")
        .execute(&pool)
        .await
        .unwrap();
    let registry = sqlite(&temp, &pool).await;
    let (grant, access) = bind_owner(case.owner);
    let objects = registry.objects(access);
    assert_eq!(
        objects.transfer_status(&grant, copy).await,
        Ok(TransferStatus::Verified)
    );
    let archive = temp.path().join(OTHER);
    let files = candidates(&archive);
    let offline = archive.with_extension("offline");
    fs::rename(&archive, &offline).unwrap();
    assert_eq!(
        objects.switch_transfer(&grant, copy).await,
        Err(StorageError::Unavailable)
    );
    let mut reader = objects
        .open_range(&grant, copy.reference, range(4, 5))
        .await
        .unwrap();
    assert_eq!(drain(&mut *reader).await, b"exact");
    fs::rename(offline, &archive).unwrap();
    objects.switch_transfer(&grant, copy).await.unwrap();
    assert_eq!(
        objects.transfer_status(&grant, copy).await,
        Ok(TransferStatus::Switched)
    );
    assert_eq!(candidates(&archive), files);
}

#[tokio::test]
async fn restart_either_side_of_the_switch_keeps_one_reference_and_one_charge() {
    on_both_engines(async |fixture| {
        let case = prepared(&single_slot(&fixture).await).await;
        let copy = case.transfer;
        let registry = single_slot(&fixture).await;
        let (grant, access) = bind_owner(case.owner);
        let objects = registry.objects(access);
        let files = candidates(fixture.path(OTHER));
        let private = guessed_reference(&files[0], case.original);
        let mut prior = objects
            .open_range(&grant, copy.reference, range(4, 5))
            .await
            .unwrap();
        objects.switch_transfer(&grant, copy).await.unwrap();
        fs::rename(
            fixture.path(ROOT),
            fixture.path(ROOT).with_extension("offline"),
        )
        .unwrap();
        assert_eq!(drain(&mut *prior).await, b"exact");
        drop(prior);
        drop(registry);

        let registry = single_slot(&fixture).await;
        let (grant, access) = bind_owner(case.owner);
        let objects = registry.objects(access);
        assert_eq!(
            objects.transfer_status(&grant, copy).await,
            Ok(TransferStatus::Switched)
        );
        objects
            .unassign_policy(&grant, copy.assignment)
            .await
            .unwrap();
        objects.switch_transfer(&grant, copy).await.unwrap();
        objects.copy_transfer(&grant, copy).await.unwrap();
        assert_eq!(
            objects.reserve_transfer(&grant, copy, UNIX_EPOCH).await,
            Ok(Some(TransferStatus::Switched))
        );
        assert_eq!(
            objects.reserve(&grant, case.original).await,
            Ok(WriteStatus::Published(copy.reference))
        );
        assert_eq!(
            objects.publish(&grant, case.original.id).await,
            Ok(copy.reference)
        );
        assert_eq!(
            objects.publish(&grant, copy.id).await,
            Err(StorageError::Conflict)
        );
        rejects_open(
            &objects,
            &grant,
            private,
            range(0, 0),
            StorageError::Missing,
        )
        .await;
        let mut current = objects
            .open_range(&grant, copy.reference, range(0, BYTES.len() as u64))
            .await
            .unwrap();
        assert_eq!(drain(&mut *current).await, BYTES);
        assert_eq!(candidates(fixture.path(OTHER)), files);
        assert_eq!(
            objects
                .reserve(&grant, request(case.destination, b""))
                .await,
            Err(StorageError::Capacity)
        );
    })
    .await;
}

#[tokio::test]
async fn concurrent_switches_do_not_fall_back_to_the_retained_source_during_an_outage() {
    on_both_engines(async |fixture| {
        let registry = fixture.connect().await;
        let peer = fixture.connect().await;
        let case = prepared(&registry).await;
        let copy = case.transfer;
        let (grant, access) = bind_owner(case.owner);
        let objects = registry.objects(access);
        let (other, access) = bind_owner(case.owner);
        let second = peer.objects(access);
        let mut prior = objects
            .open_range(&grant, copy.reference, range(0, BYTES.len() as u64))
            .await
            .unwrap();
        let results = tokio::join!(
            objects.switch_transfer(&grant, copy),
            second.switch_transfer(&other, copy)
        );
        assert_eq!(results, (Ok(()), Ok(())));
        let archive = fixture.path(OTHER);
        let offline = archive.with_extension("offline");
        fs::rename(archive, &offline).unwrap();
        rejects_open(
            &objects,
            &grant,
            copy.reference,
            range(0, 0),
            StorageError::Unavailable,
        )
        .await;
        assert_eq!(drain(&mut *prior).await, BYTES);
        fs::rename(offline, archive).unwrap();
        let mut current = second
            .open_range(&other, copy.reference, range(4, 5))
            .await
            .unwrap();
        let receipt = release(copy.reference);
        objects.release(&grant, receipt).await.unwrap();
        second.release(&other, receipt).await.unwrap();
        objects.switch_transfer(&grant, copy).await.unwrap();
        rejects_open(
            &objects,
            &grant,
            copy.reference,
            range(0, 0),
            StorageError::Missing,
        )
        .await;
        assert_eq!(drain(&mut *current).await, b"exact");
        assert_eq!(fs::read(&candidates(fixture.path(ROOT))[0]).unwrap(), BYTES);
    })
    .await;
}

#[tokio::test]
async fn a_withdrawn_assignment_cannot_switch_a_verified_copy() {
    on_both_engines(async |fixture| {
        let registry = fixture.connect().await;
        let case = prepared(&registry).await;
        let copy = case.transfer;
        let (grant, access) = bind_owner(case.owner);
        let objects = registry.objects(access);
        objects
            .unassign_policy(&grant, copy.assignment)
            .await
            .unwrap();
        assert_eq!(
            objects.switch_transfer(&grant, copy).await,
            Err(StorageError::Conflict)
        );
        assert_eq!(
            objects.transfer_status(&grant, copy).await,
            Ok(TransferStatus::Verified)
        );
    })
    .await;
}

#[tokio::test]
async fn even_an_equivalent_policy_edit_invalidates_switch_approval() {
    on_both_engines(async |fixture| {
        let registry = fixture.connect().await;
        let case = prepared(&registry).await;
        let copy = case.transfer;
        let (grant, access) = bind_owner(case.owner);
        let objects = registry.objects(access);
        let policy = objects
            .resolve_policy(&grant, copy.assignment)
            .await
            .unwrap();
        let (issuer, audience) = bind_caller_audience();
        let caller = issuer.issue(ProfileId::from(Uuid::new_v4()));
        registry
            .admin(&Host(audience))
            .save_policy(&caller, Some(copy.assignment.policy), "Edited", policy)
            .await
            .unwrap();
        assert_eq!(
            objects.switch_transfer(&grant, copy).await,
            Err(StorageError::Conflict)
        );
        assert_eq!(
            objects.transfer_status(&grant, copy).await,
            Ok(TransferStatus::Verified)
        );
    })
    .await;
}

#[tokio::test]
async fn only_a_live_verified_request_from_the_owner_can_switch() {
    on_both_engines(async |fixture| {
        let registry = fixture.connect().await;
        let case = setup(&registry).await;
        let copy = case.transfer;
        let (grant, access) = bind_owner(case.owner);
        let objects = registry.objects(access);
        objects
            .reserve_transfer(&grant, copy, UNIX_EPOCH + AGE)
            .await
            .unwrap();
        assert_eq!(
            objects.switch_transfer(&grant, copy).await,
            Err(StorageError::Conflict)
        );
        objects.copy_transfer(&grant, copy).await.unwrap();
        let (wrong, _) = bind_owner(case.owner);
        assert_eq!(
            objects.switch_transfer(&wrong, copy).await,
            Err(StorageError::Forbidden)
        );
        let mut changed = copy;
        changed.finalized_at += Duration::from_nanos(1);
        assert_eq!(
            objects.switch_transfer(&grant, changed).await,
            Err(StorageError::Conflict)
        );
        objects
            .release(&grant, release(copy.reference))
            .await
            .unwrap();
        assert_eq!(
            objects.switch_transfer(&grant, copy).await,
            Err(StorageError::Missing)
        );
        assert_eq!(
            objects.transfer_status(&grant, copy).await,
            Ok(TransferStatus::Verified)
        );
    })
    .await;
}

#[tokio::test]
async fn a_replaced_source_or_damaged_destination_stops_the_switch() {
    on_both_engines(async |fixture| {
        let registry = fixture.connect().await;
        let case = prepared(&registry).await;
        let copy = case.transfer;
        let (grant, access) = bind_owner(case.owner);
        let objects = registry.objects(access);
        let source = fixture.path(ROOT);
        let original = source.with_extension("offline");
        fs::rename(source, &original).unwrap();
        fs::create_dir(source).unwrap();
        assert_eq!(
            objects.switch_transfer(&grant, copy).await,
            Err(StorageError::WrongRoot)
        );
        fs::remove_dir(source).unwrap();
        fs::rename(original, source).unwrap();
        fs::write(&candidates(fixture.path(OTHER))[0], b"short").unwrap();
        assert_eq!(
            objects.switch_transfer(&grant, copy).await,
            Err(StorageError::Unverified)
        );
        assert_eq!(
            objects.transfer_status(&grant, copy).await,
            Ok(TransferStatus::Verified)
        );
        let mut reader = objects
            .open_range(&grant, copy.reference, range(0, BYTES.len() as u64))
            .await
            .unwrap();
        assert_eq!(drain(&mut *reader).await, BYTES);
    })
    .await;
}
