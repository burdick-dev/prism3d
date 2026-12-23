use prism3d_contracts::snapshots_v1::{
    Artifact, CaptureFailure, DatabaseFormat, ExternalRequirement, Grant, HandoffAction,
    HandoffScope, Header, History, Image, InstallationSnapshots, ManagedVersion, ManifestError,
    Module, ObjectPin, Operation, OwnerAction, OwnerCapture, OwnerImage, OwnerScope, PinRequest,
    Product, RegisteredOwner, Release, ReleaseStep, SnapshotBytes, SnapshotError, SnapshotKey,
    SnapshotOwner, SnapshotStorage, Status, StoragePins, StorageScope, VERSION,
};
use prism3d_contracts::storage::objects_v1::{Content, LocationId, ObjectRef, OwnerId};

const _: () = assert!(VERSION == 1);

// Compile against the public object-safe ports, without a fake backup runtime
// that merely returns the status or bytes a test configured it to return.
const _: fn(&dyn InstallationSnapshots, &Grant<HandoffScope>, SnapshotKey, Artifact) =
    |port, grant, key, artifact| {
        let _: Operation<'_, Status> = port.request(grant, key);
        let _: Operation<'_, Status> = port.status(grant, key);
        let _: Operation<'_, Box<dyn SnapshotBytes>> = port.open(grant, key, artifact);
        let _: Operation<'_, ()> = port.release(grant, key);
    };

const _: fn(&dyn SnapshotOwner, &Grant<OwnerScope>, SnapshotKey, OwnerImage) =
    |port, grant, key, image| {
        let _: Operation<'_, OwnerCapture> = port.capture(grant, key);
        let _: Operation<'_, Box<dyn SnapshotBytes>> = port.open_image(grant, key, image);
        let _: Operation<'_, ()> = port.release(grant, key);
    };

type StorageClient =
    fn(&dyn SnapshotStorage, &Grant<StorageScope>, &PinRequest, SnapshotKey, ObjectPin);
const _: StorageClient = |port, grant, request, key, pin| {
    let _: Operation<'_, StoragePins> = port.pin(grant, request);
    let _: Operation<'_, Box<dyn SnapshotBytes>> = port.open_object(grant, key, pin);
    let _: Operation<'_, ()> = port.release(grant, key);
};

const _: fn(&mut dyn SnapshotBytes, &mut [u8]) = |stream, buffer| {
    let _: Operation<'_, usize> = stream.read(buffer);
};

const _: fn(Header, OwnerCapture, StoragePins) = |header, report, pins| {
    let Header { key, release } = header;
    let SnapshotKey { history, id: _ } = key;
    let History {
        installation: _,
        timeline: _,
    } = history;
    let Release {
        product: _,
        build: _,
    } = release;
    let OwnerCapture {
        key: _,
        image,
        objects,
        requirements,
    } = report;
    let OwnerImage { owner, image } = image;
    let RegisteredOwner {
        namespace,
        module: _,
    } = owner;
    let Image {
        id: _,
        owner_version: _,
        schema_version: _,
        format: _,
        content,
    } = image;
    let StoragePins {
        key: _,
        objects: pins,
    } = pins;
    let _: (
        OwnerId,
        Content,
        Vec<ObjectRef>,
        Vec<ExternalRequirement>,
        Vec<ObjectPin>,
    ) = (namespace, content, objects, requirements, pins);
};

const _: fn(Artifact) = |artifact| match artifact {
    Artifact::Image(OwnerImage { owner: _, image: _ }) => (),
    Artifact::Object(ObjectPin {
        version: ManagedVersion { owner, reference },
        location,
    }) => {
        let _: (OwnerId, ObjectRef, LocationId) = (owner, reference, location);
    }
};

const _: fn(HandoffScope, OwnerScope, StorageScope) = |handoff, owner, storage| {
    let HandoffScope { key: _, action } = handoff;
    match action {
        HandoffAction::Request
        | HandoffAction::Status
        | HandoffAction::Open(_)
        | HandoffAction::Release => (),
    }
    let OwnerScope {
        key: _,
        owner: _,
        action,
    } = owner;
    match action {
        OwnerAction::Capture | OwnerAction::Open(_) | OwnerAction::Release => (),
    }
    match storage {
        StorageScope::Pin(_) | StorageScope::Release(_) => (),
        StorageScope::Open { key: _, pin: _ } => (),
    }
};

const _: fn(Status, CaptureFailure, ReleaseStep, SnapshotError, ManifestError) =
    |status, failure, release, error, manifest| {
        match status {
            Status::Capturing
            | Status::Failed(_)
            | Status::Ready(_)
            | Status::Releasing
            | Status::Released => (),
        }
        match failure {
            CaptureFailure::Interrupted
            | CaptureFailure::OwnerUnavailable(_)
            | CaptureFailure::OwnerExportFailed(_)
            | CaptureFailure::Storage(_)
            | CaptureFailure::Incomplete(_) => (),
        }
        match release {
            ReleaseStep::Fence | ReleaseStep::Resume | ReleaseStep::AlreadyReleased => (),
        }
        match error {
            SnapshotError::Forbidden
            | SnapshotError::Missing
            | SnapshotError::NotReady
            | SnapshotError::Released
            | SnapshotError::Unavailable
            | SnapshotError::ExportFailed
            | SnapshotError::Conflict
            | SnapshotError::Uncertain
            | SnapshotError::Diverged
            | SnapshotError::Unverified
            | SnapshotError::Storage(_) => (),
        }
        match manifest {
            ManifestError::InvalidRoster
            | ManifestError::WrongPoint
            | ManifestError::UnexpectedOwner
            | ManifestError::MissingOwner
            | ManifestError::DuplicateReference
            | ManifestError::UnexpectedPin
            | ManifestError::MissingPin => (),
        }
    };

const _: fn(Product, Module, DatabaseFormat, ExternalRequirement) =
    |product, module, format, prerequisite| {
        match product {
            Product::Printers | Product::Filament | Product::Projects | Product::Workshop => (),
        }
        match module {
            Module::Host
            | Module::Storage
            | Module::Observations
            | Module::Machines
            | Module::Filament
            | Module::Projects
            | Module::Production => (),
        }
        match format {
            DatabaseFormat::SqliteOnlineBackup | DatabaseFormat::PostgresExport => (),
        }
        match prerequisite {
            ExternalRequirement::Data(_) | ExternalRequirement::Key(_) => (),
        }
    };
