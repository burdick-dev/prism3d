use prism3d_contracts::storage::objects_v1::{
    ByteRange, ByteStream, Content, LocationId, ManagedObjects, ObjectId, ObjectRef, Operation,
    OwnerGrant, OwnerId, ReleaseId, ReleaseRequest, StorageError, VERSION, WriteId, WriteRequest,
    WriteStatus, bind_owner,
};
use uuid::Uuid;

const _: () = assert!(VERSION == 1);

// As an external caller, compile against the exact v1 methods and types
// without a fake Storage engine that just repeats the lifecycle spec.
const _: fn(&dyn ManagedObjects, &OwnerGrant, &mut dyn ByteStream) = |port, grant, bytes| {
    let content = Content {
        bytes: 9,
        sha256: [3; 32],
    };
    let write = WriteRequest {
        id: WriteId::from(Uuid::from_u128(1)),
        location: LocationId::from(Uuid::from_u128(2)),
        content,
    };
    let reference = ObjectRef {
        object: ObjectId::from(Uuid::from_u128(3)),
        content,
    };
    let release = ReleaseRequest {
        id: ReleaseId::from(Uuid::from_u128(4)),
        reference,
    };
    let _: Operation<'_, WriteStatus> = port.reserve(grant, write);
    let _: Operation<'_, ()> = port.stage(grant, write.id, bytes);
    let _: Operation<'_, ()> = port.verify(grant, write.id);
    let _: Operation<'_, ObjectRef> = port.publish(grant, write.id);
    let _: Operation<'_, WriteStatus> = port.write_status(grant, write.id);
    let _: Operation<'_, ()> = port.abandon(grant, write.id);
    let _: Operation<'_, Box<dyn ByteStream>> = port.open_range(
        grant,
        reference,
        ByteRange {
            offset: 1,
            length: 2,
        },
    );
    let _: Operation<'_, ()> = port.release(grant, release);
    let _: Operation<'_, usize> = bytes.read(&mut [0; 8]);
};

const _: fn(WriteStatus) -> Option<ObjectRef> = |state| match state {
    WriteStatus::Published(reference) => Some(reference),
    WriteStatus::Reserved
    | WriteStatus::Staged
    | WriteStatus::Verified
    | WriteStatus::Abandoned => None,
};

const _: fn(StorageError) = |error| match error {
    StorageError::Forbidden
    | StorageError::Unavailable
    | StorageError::Missing
    | StorageError::WrongRoot
    | StorageError::Uncertain
    | StorageError::Conflict
    | StorageError::Unverified
    | StorageError::InvalidRange
    | StorageError::Capacity => (),
};

#[test]
fn a_registered_grant_resolves_only_its_durable_owner_namespace() {
    let projects = OwnerId::from(Uuid::from_u128(1));
    let machines = OwnerId::from(Uuid::from_u128(2));
    let (projects_grant, projects_access) = bind_owner(projects);
    let (machines_grant, machines_access) = bind_owner(machines);

    assert_eq!(projects_access.authorize(&projects_grant), Ok(projects));
    assert_eq!(machines_access.authorize(&machines_grant), Ok(machines));
    assert_eq!(
        projects_access.authorize(&machines_grant),
        Err(StorageError::Forbidden)
    );
}

#[test]
fn a_previous_release_registration_does_not_authorize_the_same_owner_after_restart() {
    let projects = OwnerId::from(Uuid::from_u128(1));
    let (old_grant, _) = bind_owner(projects);
    let (new_grant, new_access) = bind_owner(projects);

    assert_eq!(new_access.authorize(&new_grant), Ok(projects));
    assert_eq!(
        new_access.authorize(&old_grant),
        Err(StorageError::Forbidden)
    );
}

#[test]
fn a_range_may_end_at_eof_but_may_not_extend_beyond_it() {
    let exact = ByteRange {
        offset: 2,
        length: 3,
    };

    assert!(exact.fits(5));
    assert!(!exact.fits(4));
}

#[test]
fn empty_ranges_are_valid_at_eof_but_not_after_it() {
    assert!(
        ByteRange {
            offset: 0,
            length: 0
        }
        .fits(0)
    );
    assert!(
        ByteRange {
            offset: 5,
            length: 0
        }
        .fits(5)
    );
    assert!(
        !ByteRange {
            offset: 6,
            length: 0
        }
        .fits(5)
    );
}

#[test]
fn an_overflowing_range_does_not_fit_even_the_largest_object() {
    let overflowing = ByteRange {
        offset: u64::MAX,
        length: 1,
    };
    assert!(!overflowing.fits(u64::MAX));
}
