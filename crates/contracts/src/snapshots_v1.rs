//! Host-coordinated installation snapshot handoff. No live database handles,
//! public endpoints, backup scheduling or restore operations.

mod manifest;
mod ports;

use crate::ids::uuid_id;
use crate::storage::objects_v1::{OwnerId, StorageError};

pub use manifest::{
    Artifact, CaptureSet, DatabaseFormat, Image, ManagedVersion, Manifest, ManifestError,
    ObjectPin, OwnerCapture, OwnerImage, PinRequest, StoragePins,
};
pub use ports::{
    Grant, HandoffAction, HandoffScope, InstallationSnapshots, Operation, OwnerAction, OwnerScope,
    ScopeAccess, ScopeIssuer, SnapshotBytes, SnapshotOwner, SnapshotStorage, StorageScope,
    bind_scope,
};

/// Version of the in-process interface and its manifest schema.
pub const VERSION: u16 = 1;

uuid_id!(
    /// Durable identity of the source installation, not deployment address.
    InstallationId
);
uuid_id!(
    /// History identity retained on restart and changed on divergent restore.
    Timeline
);
uuid_id!(
    /// Retry identity for one request; never reused for another recovery point.
    SnapshotId
);
uuid_id!(
    /// Durable name of an immutable staged owner image, never a path.
    ImageId
);
uuid_id!(
    /// Non-secret identity of external data the operator must preserve.
    ExternalDataId
);
uuid_id!(
    /// Non-secret identity of a deployment key the operator must preserve.
    KeyId
);

/// Independently verified installation history.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct History {
    pub installation: InstallationId,
    pub timeline: Timeline,
}

/// Binds a snapshot to one installation history and one coordinated cut.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SnapshotKey {
    pub history: History,
    pub id: SnapshotId,
}

impl SnapshotKey {
    /// Check after authorization, against verified history outside the
    /// potentially restored snapshot records.
    ///
    /// # Errors
    /// `Missing` for another installation, `Diverged` for a different timeline.
    pub fn check_history(self, current: History) -> Result<(), SnapshotError> {
        if self.history.installation != current.installation {
            return Err(SnapshotError::Missing);
        }
        if self.history.timeline != current.timeline {
            return Err(SnapshotError::Diverged);
        }
        Ok(())
    }
}

/// Product composition, independent of Compose, Helm or Home Assistant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Product {
    Printers,
    Filament,
    Projects,
    Workshop,
}

/// Digest identifying the exact application build, resolved by packaging.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReleaseBuild(pub [u8; 32]);

/// Product and exact build that produced the snapshot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Release {
    pub product: Product,
    pub build: ReleaseBuild,
}

/// Metadata of the source recovery point; contains no proof or credential.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Header {
    pub key: SnapshotKey,
    pub release: Release,
}

/// Owner implementation version interpreting the image.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OwnerVersion(pub u32);

/// Owner's migration version of the captured schema.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SchemaVersion(pub u64);

/// Stable role of a data owner, not a frontend app name or a release roster.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Module {
    Host,
    Storage,
    Observations,
    Machines,
    Filament,
    Projects,
    Production,
}

/// A data owner from the release's frozen registration, not inferred from
/// successful responses. Settings owns no data store.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RegisteredOwner {
    pub namespace: OwnerId,
    pub module: Module,
}

/// A recovery prerequisite by identity only. This is not a source of keys,
/// connecting credentials, URLs or files.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ExternalRequirement {
    Data(ExternalDataId),
    Key(KeyId),
}

/// Typed refusal for the handoff and its participating ports.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum SnapshotError {
    #[error("the snapshot action is not authorized")]
    Forbidden,
    #[error("the exact snapshot or artifact is absent in the authorized scope")]
    Missing,
    #[error("the snapshot cannot be copied because capture is not complete")]
    NotReady,
    #[error("release has fenced new snapshot readers")]
    Released,
    #[error("a required port or exact artifact is unavailable")]
    Unavailable,
    #[error("an image export failed")]
    ExportFailed,
    #[error("the requested binding or lifecycle state conflicts")]
    Conflict,
    #[error("the snapshot's durable state or the operation outcome is uncertain")]
    Uncertain,
    #[error("the snapshot belongs to a different timeline")]
    Diverged,
    #[error("the exact bytes could not be verified")]
    Unverified,
    #[error("Storage could not serve the snapshot")]
    Storage(#[from] StorageError),
}

/// Why capture failed without publishing a ready manifest.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaptureFailure {
    Interrupted,
    OwnerUnavailable(OwnerId),
    OwnerExportFailed(OwnerId),
    Storage(StorageError),
    Incomplete(ManifestError),
}

/// Verified durable state of a request. An unknown outcome is an error, not a
/// status guessed from staged files or surviving partial receipts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    Capturing,
    Failed(CaptureFailure),
    Ready(Box<Manifest>),
    Releasing,
    Released,
}

/// Next release action given a verified durable status.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReleaseStep {
    /// Durably fence new reads and late readiness before removing protection.
    Fence,
    /// Resume cleanup of this snapshot only; retain protection for open readers.
    Resume,
    /// Return the verified prior release result; do not clear any other holds.
    AlreadyReleased,
}

impl Status {
    /// Check whether this exact complete set can first become ready. Apply
    /// against the verified durable state, fenced with release through commit.
    /// A lost successful reply is reconciled by reading status, not by
    /// republishing a set under the same key.
    ///
    /// # Errors
    /// Refuses another point, an already resolved capture or a fenced release.
    pub fn check_publish(
        &self,
        key: SnapshotKey,
        manifest: &Manifest,
    ) -> Result<(), SnapshotError> {
        match self {
            Self::Capturing if manifest.header().key == key => Ok(()),
            Self::Capturing | Self::Failed(_) | Self::Ready(_) => Err(SnapshotError::Conflict),
            Self::Releasing | Self::Released => Err(SnapshotError::Released),
        }
    }

    /// Check exact manifest membership before opening. Check authority and
    /// history first; acquire reader protection under the same release fence.
    ///
    /// # Errors
    /// Rejects a different point, unlisted artifacts, incomplete captures or
    /// fenced releases.
    pub fn check_open(&self, key: SnapshotKey, artifact: Artifact) -> Result<(), SnapshotError> {
        match self {
            Self::Ready(manifest) if manifest.header().key != key => Err(SnapshotError::Conflict),
            Self::Ready(manifest) => manifest.check_artifact(artifact),
            Self::Capturing | Self::Failed(_) => Err(SnapshotError::NotReady),
            Self::Releasing | Self::Released => Err(SnapshotError::Released),
        }
    }

    /// Decide whether to fence first, resume or acknowledge a verified retry.
    /// The adapter must order its effect against opens and late completions.
    #[must_use]
    pub fn release_step(&self) -> ReleaseStep {
        match self {
            Self::Capturing | Self::Failed(_) | Self::Ready(_) => ReleaseStep::Fence,
            Self::Releasing => ReleaseStep::Resume,
            Self::Released => ReleaseStep::AlreadyReleased,
        }
    }
}
