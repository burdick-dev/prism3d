use prism3d_contracts::{
    snapshots_v1::{
        CaptureSet, DatabaseFormat, ExternalRequirement, Header, History, Image, ManagedVersion,
        Module, ObjectPin, OwnerCapture, OwnerImage, OwnerVersion, Product, RegisteredOwner,
        Release, ReleaseBuild, SchemaVersion, SnapshotKey, StoragePins,
    },
    storage::objects_v1::{Content, ObjectRef},
};
use uuid::Uuid;

#[path = "snapshots_v1/authority.rs"]
mod authority;
#[path = "snapshots_v1/compatibility.rs"]
mod compatibility;
#[path = "snapshots_v1/handoff.rs"]
mod handoff;
#[path = "snapshots_v1/manifest.rs"]
mod manifest;

fn id<T: From<Uuid>>(number: u128) -> T {
    Uuid::from_u128(number).into()
}

fn key() -> SnapshotKey {
    SnapshotKey {
        history: History {
            installation: id(1),
            timeline: id(2),
        },
        id: id(3),
    }
}

fn header() -> Header {
    Header {
        key: key(),
        release: Release {
            product: Product::Filament,
            build: ReleaseBuild([91; 32]),
        },
    }
}

const MODULES: [Module; 4] = [
    Module::Host,
    Module::Storage,
    Module::Observations,
    Module::Filament,
];

fn roster() -> [RegisteredOwner; 4] {
    [
        owner(10, MODULES[0]),
        owner(11, MODULES[1]),
        owner(12, MODULES[2]),
        owner(13, MODULES[3]),
    ]
}

fn owner(number: u128, module: Module) -> RegisteredOwner {
    RegisteredOwner {
        namespace: id(number),
        module,
    }
}

fn content(bytes: u8) -> Content {
    Content {
        bytes: u64::from(bytes),
        sha256: [bytes; 32],
    }
}

fn archive() -> ObjectRef {
    ObjectRef {
        object: id(60),
        content: content(17),
    }
}

fn owner_image(owner: RegisteredOwner, image: u128) -> OwnerImage {
    OwnerImage {
        owner,
        image: Image {
            id: id(image),
            owner_version: OwnerVersion(7),
            schema_version: SchemaVersion(15),
            format: if owner.module == Module::Filament {
                DatabaseFormat::PostgresExport
            } else {
                DatabaseFormat::SqliteOnlineBackup
            },
            content: content(42),
        },
    }
}

fn reports() -> Vec<OwnerCapture> {
    roster()
        .into_iter()
        .zip(20_u128..)
        .map(|(owner, image)| OwnerCapture {
            key: key(),
            image: owner_image(owner, image),
            objects: if owner.module == Module::Observations {
                vec![archive()]
            } else {
                vec![]
            },
            requirements: match owner.module {
                Module::Host | Module::Storage => vec![ExternalRequirement::Key(id(80))],
                Module::Observations => vec![ExternalRequirement::Data(id(81))],
                Module::Machines | Module::Filament | Module::Projects | Module::Production => {
                    vec![]
                }
            },
        })
        .collect()
}

fn pin() -> ObjectPin {
    ObjectPin {
        version: ManagedVersion {
            owner: id(12),
            reference: archive(),
        },
        location: id(70),
    }
}

fn capture() -> CaptureSet {
    CaptureSet::collect(header(), &roster(), reports()).unwrap()
}

fn pins() -> StoragePins {
    StoragePins {
        key: key(),
        objects: vec![pin()],
    }
}
