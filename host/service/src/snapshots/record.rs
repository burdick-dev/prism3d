//! Host-private journal encoding. The contract is not a persistence model:
//! never deserialize a Manifest, proof, or ready decision directly.
use prism3d_contracts::snapshots_v1::*;
use prism3d_contracts::storage::objects_v1::{Content, ObjectRef, StorageError};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Serialize, Deserialize)]
#[serde(remote = "Product")]
enum ProductName {
    Printers,
    Filament,
    Projects,
    Workshop,
}

#[derive(Serialize, Deserialize)]
#[serde(remote = "Module")]
enum Role {
    Host,
    Storage,
    Observations,
    Machines,
    Filament,
    Projects,
    Production,
}

#[derive(Serialize, Deserialize)]
#[serde(remote = "DatabaseFormat")]
enum Format {
    SqliteOnlineBackup,
    PostgresExport,
}

#[derive(Serialize, Deserialize)]
#[serde(remote = "StorageError")]
enum PinError {
    Forbidden,
    Unavailable,
    Missing,
    WrongRoot,
    Uncertain,
    Conflict,
    Unverified,
    InvalidRange,
    Capacity,
}

#[derive(Serialize, Deserialize)]
#[serde(remote = "ManifestError")]
enum SetError {
    InvalidRoster,
    WrongPoint,
    UnexpectedOwner,
    MissingOwner,
    DuplicateReference,
    UnexpectedPin,
    MissingPin,
}

#[derive(Serialize, Deserialize)]
pub(super) enum Failure {
    Interrupted,
    OwnerUnavailable(Uuid),
    OwnerExportFailed(Uuid),
    Storage(#[serde(with = "PinError")] StorageError),
    Incomplete(#[serde(with = "SetError")] ManifestError),
}

impl Failure {
    pub fn status(&self) -> Status {
        Status::Failed(match *self {
            Self::Interrupted => CaptureFailure::Interrupted,
            Self::OwnerUnavailable(id) => CaptureFailure::OwnerUnavailable(id.into()),
            Self::OwnerExportFailed(id) => CaptureFailure::OwnerExportFailed(id.into()),
            Self::Storage(error) => CaptureFailure::Storage(error),
            Self::Incomplete(error) => CaptureFailure::Incomplete(error),
        })
    }
}

#[derive(Serialize, Deserialize)]
struct Owner {
    namespace: Uuid,
    #[serde(with = "Role")]
    module: Module,
}

impl From<RegisteredOwner> for Owner {
    fn from(owner: RegisteredOwner) -> Self {
        Self {
            namespace: owner.namespace.into(),
            module: owner.module,
        }
    }
}

impl Owner {
    fn registration(&self) -> RegisteredOwner {
        RegisteredOwner {
            namespace: self.namespace.into(),
            module: self.module,
        }
    }
}

#[derive(Serialize, Deserialize)]
struct Export {
    owner: Owner,
    image: Uuid,
    owner_version: u32,
    schema_version: u64,
    #[serde(with = "Format")]
    format: DatabaseFormat,
    bytes: u64,
    sha256: [u8; 32],
}

#[derive(Serialize, Deserialize)]
struct Pin {
    owner: Uuid,
    object: Uuid,
    location: Uuid,
    bytes: u64,
    sha256: [u8; 32],
}

#[derive(Serialize, Deserialize)]
enum Requirement {
    Key(Uuid),
    Data(Uuid),
}

#[derive(Serialize, Deserialize)]
pub(super) struct Inventory {
    images: Vec<Export>,
    pins: Vec<Pin>,
    requirements: Vec<Requirement>,
}

impl From<&Manifest> for Inventory {
    fn from(manifest: &Manifest) -> Self {
        let images = manifest
            .images()
            .iter()
            .map(|entry| {
                let image = entry.image;
                Export {
                    owner: entry.owner.into(),
                    image: image.id.into(),
                    owner_version: image.owner_version.0,
                    schema_version: image.schema_version.0,
                    format: image.format,
                    bytes: image.content.bytes,
                    sha256: image.content.sha256,
                }
            })
            .collect();
        let pins = manifest
            .objects()
            .map(|pin| {
                let reference = pin.version.reference;
                Pin {
                    owner: pin.version.owner.into(),
                    object: reference.object.into(),
                    location: pin.location.into(),
                    bytes: reference.content.bytes,
                    sha256: reference.content.sha256,
                }
            })
            .collect();
        let requirements = manifest
            .requirements()
            .map(|item| match item {
                ExternalRequirement::Data(id) => Requirement::Data(id.into()),
                ExternalRequirement::Key(id) => Requirement::Key(id.into()),
            })
            .collect();
        Self {
            images,
            pins,
            requirements,
        }
    }
}

impl Inventory {
    /// Rebuild the selection independently of current live references.
    pub fn restore(
        &self,
        header: Header,
        roster: &[RegisteredOwner],
    ) -> Result<(CaptureSet, StoragePins), SnapshotError> {
        let mut reports: Vec<_> = self
            .images
            .iter()
            .map(|entry| OwnerCapture {
                key: header.key,
                image: OwnerImage {
                    owner: entry.owner.registration(),
                    image: Image {
                        id: entry.image.into(),
                        owner_version: OwnerVersion(entry.owner_version),
                        schema_version: SchemaVersion(entry.schema_version),
                        format: entry.format,
                        content: Content {
                            bytes: entry.bytes,
                            sha256: entry.sha256,
                        },
                    },
                },
                objects: Vec::new(),
                requirements: Vec::new(),
            })
            .collect();
        // Requirements are an installation-wide set, not per-owner authority.
        let first = reports.first_mut().ok_or(SnapshotError::Uncertain)?;
        first.requirements = self
            .requirements
            .iter()
            .map(|item| match *item {
                Requirement::Data(id) => ExternalRequirement::Data(id.into()),
                Requirement::Key(id) => ExternalRequirement::Key(id.into()),
            })
            .collect();
        let mut objects = Vec::with_capacity(self.pins.len());
        for pin in &self.pins {
            let owner = pin.owner.into();
            let report = reports
                .iter_mut()
                .find(|r| r.image.owner.namespace == owner)
                .ok_or(SnapshotError::Uncertain)?;
            let reference = ObjectRef {
                object: pin.object.into(),
                content: Content {
                    bytes: pin.bytes,
                    sha256: pin.sha256,
                },
            };
            report.objects.push(reference);
            objects.push(ObjectPin {
                version: ManagedVersion { owner, reference },
                location: pin.location.into(),
            });
        }
        let set = CaptureSet::collect(header, roster, reports)
            .map_err(|_invalid| SnapshotError::Uncertain)?;
        Ok((
            set,
            StoragePins {
                key: header.key,
                objects,
            },
        ))
    }
}

#[derive(Serialize, Deserialize)]
pub(super) enum Phase {
    Capturing,
    Failed(Failure),
    Ready(Inventory),
    Releasing,
    Released,
}

#[derive(Serialize, Deserialize)]
pub(super) struct Record {
    version: u16,
    installation: Uuid,
    timeline: Uuid,
    id: Uuid,
    #[serde(with = "ProductName")]
    product: Product,
    build: [u8; 32],
    owners: Vec<Owner>,
    pub phase: Phase,
    pub pin_started: bool,
}

impl Record {
    pub fn new(header: Header, roster: &[RegisteredOwner]) -> Self {
        Self {
            version: VERSION,
            installation: header.key.history.installation.into(),
            timeline: header.key.history.timeline.into(),
            id: header.key.id.into(),
            product: header.release.product,
            build: header.release.build.0,
            owners: roster.iter().copied().map(Owner::from).collect(),
            phase: Phase::Capturing,
            pin_started: false,
        }
    }

    pub fn header(&self) -> Header {
        Header {
            key: SnapshotKey {
                history: History {
                    installation: self.installation.into(),
                    timeline: self.timeline.into(),
                },
                id: self.id.into(),
            },
            release: Release {
                product: self.product,
                build: ReleaseBuild(self.build),
            },
        }
    }

    pub fn check(&self, key: SnapshotKey, roster: &[RegisteredOwner]) -> Result<(), SnapshotError> {
        if self.version != VERSION
            || self.header().key != key
            || !self
                .owners
                .iter()
                .map(Owner::registration)
                .eq(roster.iter().copied())
        {
            return Err(SnapshotError::Conflict);
        }
        Ok(())
    }
}
