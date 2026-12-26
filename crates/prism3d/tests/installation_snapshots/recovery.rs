use prism3d::custody::Decision;
use prism3d_contracts::storage::objects_v1::{StorageError, bind_owner};
use prism3d_storage::registry::ReclaimTarget;

use super::*;
use retirement::charge;

#[tokio::test]
async fn a_rebind_cannot_silently_adopt_another_reconciled_timeline() {
    let w = Workshop::new().await;
    drop(w.connect());
    let mut changed = w.supervisor.record.write().await;
    let timeline = Uuid::new_v4().into();
    changed.proof.history.timeline = timeline;
    changed.proof.reconciled = witness::reviewed(timeline);
    drop(changed);
    assert_eq!(w.bind(w.owners()).err(), Some(SnapshotError::Diverged));
}

#[tokio::test]
async fn a_draining_reader_excludes_replacement_but_cannot_keep_writers_authorized() {
    let w = Workshop::new().await;
    let client = w.connect();
    let manifest = capture_during_writes(&w, &client).await;
    let reader = client
        .open(Artifact::Object(manifest.objects().next().unwrap()))
        .await
        .unwrap();
    drop(client);
    assert_eq!(w.bind(w.owners()).err(), Some(SnapshotError::Conflict));
    assert_eq!(
        w.installation.writer(point().history).await.err(),
        Some(SnapshotError::Unavailable)
    );
    assert_eq!(copy(reader).await, observations::ARCHIVE);
    let _restarted = w.connect();
}

#[tokio::test]
async fn cancelling_the_caller_does_not_release_a_writer_still_doing_blocking_io() {
    let w = Workshop::new().await;
    let client = w.connect();
    let target = retirement::target(&w).await;
    let storage = w.installation.storage();
    w.archive.unlink(storage).await;
    let (grant, access) = bind_owner(target.owner);
    let objects = storage.objects(access);
    w.supervisor.record.write().await.decision = Some((
        target.release.reference.object,
        point().history,
        Decision::Released(target),
    ));
    let writer = w.installation.writer(point().history).await.unwrap();
    let (started, entered) = tokio::sync::oneshot::channel();
    let (resume, wait) = std::sync::mpsc::channel();
    let (finished, drained) = tokio::sync::oneshot::channel();
    let caller = tokio::spawn(async move {
        tokio::task::spawn_blocking(move || {
            started.send(()).unwrap();
            wait.recv().unwrap();
            drop(writer);
            finished.send(()).unwrap();
        })
        .await
        .unwrap();
    });
    entered.await.unwrap();
    caller.abort();
    assert!(caller.await.unwrap_err().is_cancelled());
    assert_eq!(
        objects.reclaim_local(&grant, target.release).await,
        Err(StorageError::Conflict)
    );
    drop(client);
    assert_eq!(
        w.installation.rotate(point().history),
        Err(SnapshotError::Conflict)
    );
    assert_eq!(w.bind(w.owners()).err(), Some(SnapshotError::Conflict));
    resume.send(()).unwrap();
    drained.await.unwrap();
    let _restarted = w.connect();
    objects.reclaim_local(&grant, target.release).await.unwrap();
    assert_eq!(charge(&w, target.location).await, 0);
}

#[tokio::test]
async fn an_incomplete_or_duplicate_release_never_admits_the_handoff() {
    use prism3d_contracts::snapshots_v1::Product;
    let w = Workshop::new().await;
    for (product, role) in [
        (Product::Printers, Module::Machines),
        (Product::Projects, Module::Projects),
        (Product::Filament, Module::Filament),
    ] {
        let mut standalone = w.owners();
        standalone.release.product = product;
        standalone.peers.retain(|peer| peer.owner.module == role);
        assert_eq!(w.bind(standalone).err(), Some(SnapshotError::Unavailable));
    }
    for missing in [
        Module::Observations,
        Module::Production,
        Module::Projects,
        Module::Filament,
        Module::Machines,
    ] {
        let mut owners = w.owners();
        owners.peers.retain(|peer| peer.owner.module != missing);
        assert_eq!(w.bind(owners).err(), Some(SnapshotError::Unavailable));
    }
    let mut duplicate = w.owners();
    duplicate.peers.push(w.owners().peers.pop().unwrap());
    assert_eq!(w.bind(duplicate).err(), Some(SnapshotError::Conflict));
    let mut alias = w.owners();
    alias.storage.namespace = alias.host.namespace;
    assert_eq!(w.bind(alias).err(), Some(SnapshotError::Conflict));
    assert_eq!(
        w.installation.writer(point().history).await.err(),
        Some(SnapshotError::Unavailable)
    );
    let client = w.connect();
    assert_eq!(w.bind(w.owners()).err(), Some(SnapshotError::Conflict));
    drop(client);
    // A repeated generation cannot stand in for a missing owner, even
    // when the count is right and every reported generation matches.
    let mut duplicate = w.supervisor.record.write().await;
    duplicate.proof.generations[0] = duplicate.proof.generations[1];
    drop(duplicate);
    assert_eq!(w.bind(w.owners()).err(), Some(SnapshotError::Uncertain));
    let mut incomplete = w.supervisor.record.write().await;
    incomplete.proof.generations.pop();
    drop(incomplete);
    assert_eq!(w.bind(w.owners()).err(), Some(SnapshotError::Uncertain));
}

#[tokio::test]
async fn a_catalog_missing_the_original_pin_set_cannot_recapture_a_live_object() {
    use workshop::Catalog;
    let w = Workshop::new().await;
    let first = w.connect();
    w.archive.resume.notify_one();
    let request = first.grant(HandoffAction::Request);
    let Status::Ready(manifest) = first.port.request(&request, point()).await.unwrap() else {
        panic!("expected the original cut")
    };
    assert_eq!(manifest.objects().next(), Some(w.archive.pin));
    drop(first);
    // Simulate a catalog rolled back before the cut, keeping all IDs and
    // live bytes intact. Even an unaware supervisor cannot repair the gap.
    let rollback = "delete from storage_snapshot_pins; delete from storage_snapshot_sets;";
    let removed = match &w.catalog {
        Catalog::Sqlite(pool) => sqlx::raw_sql(rollback)
            .execute(pool)
            .await
            .unwrap()
            .rows_affected(),
        Catalog::Postgres(pool) => sqlx::raw_sql(rollback)
            .execute(pool)
            .await
            .unwrap()
            .rows_affected(),
    };
    assert_eq!(removed, 2);
    let restarted = w.connect();
    let retry = restarted.grant(HandoffAction::Request);
    assert_eq!(
        restarted.port.request(&retry, point()).await,
        Err(SnapshotError::Uncertain)
    );
    assert_eq!(
        restarted.open(Artifact::Object(w.archive.pin)).await.err(),
        Some(SnapshotError::Uncertain)
    );
}

#[tokio::test]
async fn a_deployment_outage_or_revocation_blocks_even_a_previously_admitted_stream() {
    let w = Workshop::new().await;
    let client = w.connect();
    w.archive.resume.notify_one();
    let grant = client.grant(HandoffAction::Request);
    let Status::Ready(manifest) = client.port.request(&grant, point()).await.unwrap() else {
        panic!("complete cut required")
    };
    let mut reader = client
        .open(Artifact::Image(manifest.images()[0]))
        .await
        .unwrap();
    let mut deployment = w.supervisor.record.write().await;
    assert_eq!(
        client.port.request(&grant, point()).await,
        Err(SnapshotError::Uncertain)
    );
    deployment.authorized = false;
    drop(deployment);
    assert_eq!(
        reader.read(&mut [0; 1]).await,
        Err(SnapshotError::Forbidden)
    );
    assert_eq!(
        client.port.request(&grant, point()).await,
        Err(SnapshotError::Forbidden)
    );
    w.supervisor.record.write().await.authorized = true;
    assert_eq!(reader.read(&mut [0; 1]).await, Ok(1));
}

async fn rollback_after_unlink(w: &Workshop, module: Module) {
    let storage = w.installation.storage();
    let target = retirement::target(w).await;
    w.archive.unlink(storage).await;
    let (owner_grant, access) = bind_owner(target.owner);
    let objects = storage.objects(access);
    let mut record = w.supervisor.record.write().await;
    record.decision = Some((
        target.release.reference.object,
        point().history,
        Decision::Released(target),
    ));
    let owner = record
        .proof
        .generations
        .iter_mut()
        .find(|g| g.owner.module == module)
        .unwrap();
    owner.mounted = Uuid::new_v4();
    drop(record);
    assert_eq!(
        objects.reclaim_local(&owner_grant, target.release).await,
        Err(StorageError::Uncertain)
    );
    assert_eq!(charge(w, target.location).await, 4096);
}

#[tokio::test]
async fn an_older_owner_or_catalog_requires_rotation_and_every_review_before_replay() {
    for module in [Module::Machines, Module::Storage] {
        let w = Workshop::new().await;
        let client = w.connect();
        let old = point().history;
        let grant = client.grant(HandoffAction::Request);
        rollback_after_unlink(&w, module).await;
        assert_eq!(
            client.port.request(&grant, point()).await,
            Err(SnapshotError::Diverged)
        );
        assert_eq!(
            w.installation.writer(old).await.err(),
            Some(SnapshotError::Diverged)
        );
        assert_eq!(w.installation.rotate(old), Err(SnapshotError::Conflict));
        drop(client);
        // Even making IDs and mounted generations match again is insufficient.
        for entry in &mut w.supervisor.record.write().await.proof.generations {
            entry.mounted = entry.expected;
        }
        assert_eq!(w.bind(w.owners()).err(), Some(SnapshotError::Diverged));
        let next = w.installation.rotate(old).unwrap();
        assert_ne!(old.timeline, next.timeline);
        assert_eq!(next.installation, old.installation);
        assert_eq!(w.installation.rotate(old), Err(SnapshotError::Diverged));
        let mut review = witness::reviewed(next.timeline);
        review.pins = Some(old.timeline);
        w.supervisor.record.write().await.proof.reconciled = review;
        assert_eq!(w.bind(w.owners()).err(), Some(SnapshotError::Uncertain));
        w.supervisor.record.write().await.proof.reconciled = witness::reviewed(next.timeline);
        let fresh = w.connect();
        let retry = fresh.grant(HandoffAction::Request);
        assert_eq!(
            fresh.port.request(&retry, point()).await,
            Err(SnapshotError::Diverged)
        );
        assert_eq!(
            w.installation.writer(old).await.err(),
            Some(SnapshotError::Diverged)
        );
        let _writer = w.installation.writer(next).await.unwrap();
        assert!(w.supervisor.record.try_write().is_err());
    }
}

#[tokio::test]
async fn a_live_writer_defers_capture_without_ever_installing_capture_mode() {
    let w = Workshop::new().await;
    let client = w.connect();
    let writer = w.installation.writer(point().history).await.unwrap();
    let grant = client.grant(HandoffAction::Request);
    let failed = Status::Failed(prism3d_contracts::snapshots_v1::CaptureFailure::Interrupted);
    assert_eq!(
        client.port.request(&grant, point()).await,
        Ok(failed.clone())
    );
    drop(writer);
    assert_eq!(client.port.request(&grant, point()).await, Ok(failed));
}

#[tokio::test]
async fn release_cannot_remove_a_pinned_or_open_version_even_after_rebinding() {
    let w = Workshop::new().await;
    let registry = w.installation.storage();
    let client = w.connect();
    let manifest = capture_during_writes(&w, &client).await;
    drop(client);
    let pin = w.archive.pin;
    let target = retirement::target(&w).await;
    let (grant, access) = bind_owner(target.owner);
    let objects = registry.objects(access);
    let remove = || objects.reclaim_local(&grant, target.release);
    let decide = async |decision| {
        w.supervisor.record.write().await.decision =
            Some((pin.version.reference.object, point().history, decision));
    };
    decide(Decision::Released(target)).await;
    assert_eq!(remove().await, Err(StorageError::Uncertain));
    let client = w.connect();
    assert_eq!(remove().await, Err(StorageError::Uncertain));
    assert_eq!(manifest.objects().next(), Some(pin));
    let mut reader = client.open(Artifact::Object(pin)).await.unwrap();
    let release = client.grant(HandoffAction::Release);
    client.port.release(&release, point()).await.unwrap();
    assert_eq!(charge(&w, pin.location).await, 4096);
    assert_eq!(remove().await, Err(StorageError::Unavailable));
    let mut first = [0; 1];
    assert_eq!(reader.read(&mut first).await, Ok(1));
    assert_eq!(first, [observations::ARCHIVE[0]]);
    drop(reader);
    // The caller lost the successful reply. Retry the original release on
    // a fresh port, not with the original grant or a new request ID.
    drop(client);
    let client = w.connect();
    let release = client.grant(HandoffAction::Release);
    client.port.release(&release, point()).await.unwrap();
    assert_eq!(charge(&w, pin.location).await, 4096);
    decide(Decision::Protected).await;
    assert_eq!(remove().await, Err(StorageError::Conflict));
    decide(Decision::Released(ReclaimTarget {
        write: Uuid::new_v4().into(),
        ..target
    }))
    .await;
    assert_eq!(remove().await, Err(StorageError::Uncertain));
    decide(Decision::Released(target)).await;
    let writer = w.installation.writer(point().history).await.unwrap();
    assert_eq!(remove().await, Err(StorageError::Conflict));
    drop(writer);
    remove().await.unwrap();
    remove().await.unwrap();
    assert_eq!(charge(&w, pin.location).await, 0);
    assert_eq!(
        objects.publish(&grant, target.write).await,
        Ok(target.release.reference)
    );
    assert!(w.supervisor.record.try_write().is_ok());
}
