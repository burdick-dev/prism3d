use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use crate::storage::objects_v1::{Content, LocationId, ObjectId, ObjectRef, OwnerId};

use super::{
    ExternalRequirement, Header, ImageId, OwnerVersion, RegisteredOwner, SchemaVersion,
    SnapshotError, SnapshotKey, VERSION,
};

/// How the owner produced its consistent database image.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DatabaseFormat {
    SqliteOnlineBackup,
    PostgresExport,
}

/// Immutable image identity and integrity metadata. It contains no bytes,
/// credentials, connection information or live database filename.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Image {
    pub id: ImageId,
    pub owner_version: OwnerVersion,
    pub schema_version: SchemaVersion,
    pub format: DatabaseFormat,
    pub content: Content,
}

/// Exact image in the namespace of its participating owner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OwnerImage {
    pub owner: RegisteredOwner,
    pub image: Image,
}

/// Owner's complete participation from its coordinated image view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnerCapture {
    pub key: SnapshotKey,
    pub image: OwnerImage,
    /// A set of committed references in the view, each publication listed once.
    pub objects: Vec<ObjectRef>,
    pub requirements: Vec<ExternalRequirement>,
}

/// Exact immutable logical version in its owning namespace, never a path
/// or a query for the current object.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ManagedVersion {
    pub owner: OwnerId,
    pub reference: ObjectRef,
}

type ObjectKey = (OwnerId, ObjectId);

impl ManagedVersion {
    fn identity(self) -> ObjectKey {
        (self.owner, self.reference.object)
    }
}

/// One durably readable Storage pin. Location describes the captured version;
/// it is not a route for reads and does not change when bytes move later.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ObjectPin {
    pub version: ManagedVersion,
    pub location: LocationId,
}

/// A Storage receipt for the whole requested set, not best-effort results.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoragePins {
    pub key: SnapshotKey,
    pub objects: Vec<ObjectPin>,
}

/// One exact read target in a ready manifest. A descriptor does not itself
/// authorize opening bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Artifact {
    Image(OwnerImage),
    Object(ObjectPin),
}

/// Storage pin request assembled from the complete owner roster, with
/// equality independent of report or reference order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PinRequest {
    key: SnapshotKey,
    versions: Arc<HashMap<ObjectKey, ManagedVersion>>,
}

impl PinRequest {
    /// The exact recovery point whose selected bytes will be pinned.
    #[must_use]
    pub fn key(&self) -> SnapshotKey {
        self.key
    }

    /// The distinct requested versions, in unspecified order.
    pub fn versions(&self) -> impl ExactSizeIterator<Item = ManagedVersion> + '_ {
        self.versions.values().copied()
    }
}

/// Structural refusal to assemble a ready manifest. The adapters separately
/// establish that capture and pin evidence is authoritative and durable.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ManifestError {
    #[error("the frozen owner roster is empty or contains duplicate registrations")]
    InvalidRoster,
    #[error("a report belongs to a different coordinated recovery point")]
    WrongPoint,
    #[error("an owner report is duplicated or is not in the frozen roster")]
    UnexpectedOwner,
    #[error("a registered owner did not produce an image")]
    MissingOwner,
    #[error("an owner listed the same object identity more than once")]
    DuplicateReference,
    #[error("a Storage pin duplicates or does not exactly match a selected version")]
    UnexpectedPin,
    #[error("Storage did not supply all selected versions")]
    MissingPin,
}

/// Complete owner reports, not yet ready for handoff. Keep the capture fence
/// or equivalent protection until Storage has durably pinned these versions.
pub struct CaptureSet {
    header: Header,
    images: Vec<OwnerImage>,
    requirements: HashSet<ExternalRequirement>,
    request: PinRequest,
}

impl CaptureSet {
    /// Assemble complete reports against the Host's frozen data-owner
    /// registration, never against a roster inferred from successful exports.
    ///
    /// # Errors
    /// Rejects an invalid roster, missing or unexpected reports, another
    /// recovery point or conflicting/duplicate reference identities.
    pub fn collect(
        header: Header,
        roster: &[RegisteredOwner],
        reports: Vec<OwnerCapture>,
    ) -> Result<Self, ManifestError> {
        let mut expected = registered_namespaces(roster)?;
        let mut images = Vec::with_capacity(roster.len());
        let mut requirements = HashSet::new();
        let mut versions = HashMap::new();
        for report in reports {
            if report.key != header.key {
                return Err(ManifestError::WrongPoint);
            }
            let owner = report.image.owner;
            if expected.remove(&owner.namespace) != Some(owner.module) {
                return Err(ManifestError::UnexpectedOwner);
            }
            images.push(report.image);
            requirements.extend(report.requirements);
            add_versions(&mut versions, owner.namespace, report.objects)?;
        }
        if !expected.is_empty() {
            return Err(ManifestError::MissingOwner);
        }
        Ok(Self {
            header,
            images,
            requirements,
            request: PinRequest {
                key: header.key,
                versions: Arc::new(versions),
            },
        })
    }

    /// Get the exact Storage pin selection; even an empty selection needs an
    /// authoritative receipt for this point.
    #[must_use]
    pub fn pin_request(&self) -> &PinRequest {
        &self.request
    }

    /// Seal only after Storage supplied exactly the referenced versions at
    /// the same point. Host still has to commit readiness before disclosure.
    ///
    /// # Errors
    /// Rejects a wrong point, unexpected/duplicate pins or missing versions.
    pub fn complete(self, receipt: StoragePins) -> Result<Manifest, ManifestError> {
        if receipt.key != self.header.key {
            return Err(ManifestError::WrongPoint);
        }
        let mut pins = HashMap::new();
        for pin in receipt.objects {
            let identity = pin.version.identity();
            if self.request.versions.get(&identity) != Some(&pin.version)
                || pins.insert(identity, pin).is_some()
            {
                return Err(ManifestError::UnexpectedPin);
            }
        }
        if pins.len() != self.request.versions.len() {
            return Err(ManifestError::MissingPin);
        }
        Ok(Manifest {
            header: self.header,
            images: self.images,
            pins,
            requirements: self.requirements,
        })
    }
}

fn add_versions(
    versions: &mut HashMap<ObjectKey, ManagedVersion>,
    owner: OwnerId,
    references: Vec<ObjectRef>,
) -> Result<(), ManifestError> {
    for reference in references {
        let version = ManagedVersion { owner, reference };
        if versions.insert(version.identity(), version).is_some() {
            return Err(ManifestError::DuplicateReference);
        }
    }
    Ok(())
}

fn registered_namespaces(
    roster: &[RegisteredOwner],
) -> Result<HashMap<OwnerId, super::Module>, ManifestError> {
    let mut namespaces = HashMap::new();
    let mut modules = HashSet::new();
    for owner in roster {
        if namespaces.insert(owner.namespace, owner.module).is_some()
            || !modules.insert(owner.module)
        {
            return Err(ManifestError::InvalidRoster);
        }
    }
    if ![
        super::Module::Host,
        super::Module::Storage,
        super::Module::Observations,
    ]
    .iter()
    .all(|module| modules.contains(module))
    {
        return Err(ManifestError::InvalidRoster);
    }
    Ok(namespaces)
}

/// Structurally complete v1 manifest. Not a grant, or a substitute for current
/// verification of durable readiness and protection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Manifest {
    header: Header,
    images: Vec<OwnerImage>,
    pins: HashMap<ObjectKey, ObjectPin>,
    requirements: HashSet<ExternalRequirement>,
}

impl Manifest {
    /// Identify the manifest schema independently of the package version.
    #[must_use]
    pub fn version(&self) -> u16 {
        VERSION
    }

    /// Identify the release build and recovery point.
    #[must_use]
    pub fn header(&self) -> Header {
        self.header
    }

    /// Get the exact registered owner and its image for every participant.
    #[must_use]
    pub fn images(&self) -> &[OwnerImage] {
        &self.images
    }

    /// Get exact managed versions, in unspecified order.
    pub fn objects(&self) -> impl ExactSizeIterator<Item = ObjectPin> + '_ {
        self.pins.values().copied()
    }

    /// Get non-secret external data and key identities, in unspecified order.
    pub fn requirements(&self) -> impl ExactSizeIterator<Item = ExternalRequirement> + '_ {
        self.requirements.iter().copied()
    }

    pub(super) fn check_artifact(&self, artifact: Artifact) -> Result<(), SnapshotError> {
        let listed = match artifact {
            Artifact::Image(image) => self.images.contains(&image),
            Artifact::Object(pin) => self.pins.get(&pin.version.identity()) == Some(&pin),
        };
        listed.then_some(()).ok_or(SnapshotError::Missing)
    }
}
