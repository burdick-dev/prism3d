use prism3d_contracts::snapshots_v1::{
    Artifact, CaptureSet, HandoffAction, HandoffScope, Module, OwnerAction, OwnerScope,
    SnapshotError, StorageScope, bind_scope,
};

use super::{capture, content, header, id, key, owner, owner_image, pin, reports, roster};

#[test]
fn handoff_permission_is_for_one_artifact_action_and_snapshot() {
    let (issuer, access) = bind_scope();
    let scope = HandoffScope {
        key: key(),
        action: HandoffAction::Open(Artifact::Object(pin())),
    };
    let proof = issuer.issue(scope);
    let mut other = pin();
    other.version.reference.content = content(18);

    assert_eq!(access.authorize(&proof, &scope), Ok(()));
    for outside in [
        HandoffScope {
            action: HandoffAction::Open(Artifact::Object(other)),
            ..scope
        },
        HandoffScope {
            action: HandoffAction::Open(Artifact::Image(owner_image(
                owner(12, Module::Observations),
                22,
            ))),
            ..scope
        },
        HandoffScope {
            action: HandoffAction::Release,
            ..scope
        },
        HandoffScope {
            key: prism3d_contracts::snapshots_v1::SnapshotKey { id: id(4), ..key() },
            ..scope
        },
    ] {
        assert_eq!(
            access.authorize(&proof, &outside),
            Err(SnapshotError::Forbidden)
        );
    }
}

#[test]
fn a_registered_owner_port_refuses_same_scope_proofs_from_another_registration() {
    let (first, _) = bind_scope();
    let (current, access) = bind_scope();
    let scope = OwnerScope {
        key: key(),
        owner: id(12),
        action: OwnerAction::Capture,
    };

    assert_eq!(access.authorize(&current.issue(scope), &scope), Ok(()));
    assert_eq!(
        access.authorize(&first.issue(scope), &scope),
        Err(SnapshotError::Forbidden)
    );
}

#[test]
fn capture_proof_does_not_authorize_a_different_owners_private_export() {
    let (issuer, access) = bind_scope();
    let observations = OwnerScope {
        key: key(),
        owner: id(12),
        action: OwnerAction::Capture,
    };
    let projects = OwnerScope {
        owner: id(50),
        ..observations
    };
    assert_eq!(
        access.authorize(&issuer.issue(observations), &projects),
        Err(SnapshotError::Forbidden)
    );
}

#[test]
fn an_owner_image_read_proof_cannot_open_a_different_export() {
    let (issuer, access) = bind_scope();
    let observations = owner(12, Module::Observations);
    let exact = OwnerScope {
        key: key(),
        owner: id(12),
        action: OwnerAction::Open(owner_image(observations, 22)),
    };
    let different = OwnerScope {
        action: OwnerAction::Open(owner_image(observations, 23)),
        ..exact
    };

    assert_eq!(access.authorize(&issuer.issue(exact), &exact), Ok(()));
    assert_eq!(
        access.authorize(&issuer.issue(exact), &different),
        Err(SnapshotError::Forbidden)
    );
}

#[test]
fn pin_authority_cannot_select_different_bytes_under_the_same_object_id() {
    let original = capture();
    let mut reports = reports();
    reports[2].objects[0].content = content(18);
    let different = CaptureSet::collect(header(), &roster(), reports).unwrap();
    let (issuer, access) = bind_scope();
    let scope = StorageScope::Pin(original.pin_request().clone());
    let proof = issuer.issue(scope.clone());

    assert_eq!(access.authorize(&proof, &scope), Ok(()));
    assert_eq!(
        access.authorize(&proof, &StorageScope::Pin(different.pin_request().clone())),
        Err(SnapshotError::Forbidden)
    );
    assert_eq!(
        access.authorize(&proof, &StorageScope::Release(key())),
        Err(SnapshotError::Forbidden)
    );
}
