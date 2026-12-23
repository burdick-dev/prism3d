use prism3d_contracts::{
    snapshots_v1::{
        Artifact, CaptureFailure, History, Module, ReleaseStep, SnapshotError, SnapshotKey, Status,
    },
    storage::objects_v1::StorageError,
};

use super::{capture, content, id, key, owner, owner_image, pin, pins};

#[test]
fn a_ready_snapshot_exposes_only_its_exact_image_and_object_descriptors() {
    let ready = Status::Ready(Box::new(capture().complete(pins()).unwrap()));
    let observations = owner(12, Module::Observations);
    let image = owner_image(observations, 22);
    let other_image = owner_image(observations, 23);
    let mut shifted_pin = pin();
    shifted_pin.location = id(71);
    let mut rewritten_pin = pin();
    rewritten_pin.version.reference.content = content(18);

    assert_eq!(ready.check_open(key(), Artifact::Image(image)), Ok(()));
    assert_eq!(ready.check_open(key(), Artifact::Object(pin())), Ok(()));
    for unlisted in [
        Artifact::Image(other_image),
        Artifact::Object(shifted_pin),
        Artifact::Object(rewritten_pin),
    ] {
        assert_eq!(
            ready.check_open(key(), unlisted),
            Err(SnapshotError::Missing)
        );
    }
    let other_snapshot = SnapshotKey { id: id(4), ..key() };
    assert_eq!(
        ready.check_open(other_snapshot, Artifact::Object(pin())),
        Err(SnapshotError::Conflict)
    );
}

#[test]
fn pending_interrupted_and_failed_exports_cannot_be_copied() {
    for unready in [
        Status::Capturing,
        Status::Failed(CaptureFailure::Interrupted),
        Status::Failed(CaptureFailure::OwnerUnavailable(id(12))),
        Status::Failed(CaptureFailure::OwnerExportFailed(id(12))),
        Status::Failed(CaptureFailure::Storage(StorageError::Unavailable)),
    ] {
        assert_eq!(
            unready.check_open(key(), Artifact::Object(pin())),
            Err(SnapshotError::NotReady)
        );
    }
}

#[test]
fn only_a_pending_request_can_publish_its_completed_manifest() {
    let manifest = capture().complete(pins()).unwrap();
    assert_eq!(Status::Capturing.check_publish(key(), &manifest), Ok(()));
    assert_eq!(
        Status::Capturing.check_publish(SnapshotKey { id: id(4), ..key() }, &manifest),
        Err(SnapshotError::Conflict)
    );
    for already_resolved in [
        Status::Failed(CaptureFailure::Interrupted),
        Status::Ready(Box::new(manifest.clone())),
    ] {
        assert_eq!(
            already_resolved.check_publish(key(), &manifest),
            Err(SnapshotError::Conflict)
        );
    }
}

#[test]
fn interrupted_release_stays_fenced_and_a_verified_duplicate_is_already_complete() {
    let manifest = capture().complete(pins()).unwrap();
    for new_release in [
        Status::Capturing,
        Status::Failed(CaptureFailure::Interrupted),
        Status::Ready(Box::new(manifest.clone())),
    ] {
        assert_eq!(new_release.release_step(), ReleaseStep::Fence);
    }
    assert_eq!(Status::Releasing.release_step(), ReleaseStep::Resume);
    assert_eq!(
        Status::Released.release_step(),
        ReleaseStep::AlreadyReleased
    );
    for fenced in [Status::Releasing, Status::Released] {
        assert_eq!(
            fenced.check_open(key(), Artifact::Object(pin())),
            Err(SnapshotError::Released)
        );
        assert_eq!(
            fenced.check_publish(key(), &manifest),
            Err(SnapshotError::Released)
        );
    }
}

#[test]
fn equal_snapshot_ids_do_not_cross_installation_or_restored_history() {
    let verified = key().history;
    let restored = History {
        timeline: id(9),
        ..verified
    };
    let other = History {
        installation: id(4),
        ..verified
    };
    assert_eq!(key().check_history(verified), Ok(()));
    assert_eq!(key().check_history(restored), Err(SnapshotError::Diverged));
    assert_eq!(key().check_history(other), Err(SnapshotError::Missing));
}
