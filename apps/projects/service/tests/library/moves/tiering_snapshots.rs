//! Exercise the real Projects inventory and Storage pins, not a packaged
//! installation. No other owner contributes managed bytes in this fixture.
use std::os::unix::fs::PermissionsExt;

use prism3d_contracts::snapshots_v1::*;
use prism3d_contracts::storage::objects_v1::{ByteRange, bind_owner};
use prism3d_storage::registry::{PinMode, SnapshotCustody, SnapshotPermit};
use sha2::{Digest, Sha256};

use super::*;

struct Cut {
    key: SnapshotKey,
    lineage: Uuid,
}

impl SnapshotCustody for Cut {
    type Guard = ();

    fn hold(&self, scope: &StorageScope) -> Result<SnapshotPermit<()>, SnapshotError> {
        let mode = match scope {
            StorageScope::Pin(request) if request.key() == self.key => PinMode::Capture,
            _ => PinMode::Reconcile,
        };
        Ok(SnapshotPermit {
            history: self.key.history,
            lineage: self.lineage,
            mode,
            guard: (),
        })
    }
}

async fn inventory(m: &ManagedMove, cut: &Cut) -> PinRequest {
    let root = tempfile::Builder::new()
        .permissions(std::fs::Permissions::from_mode(0o700))
        .tempdir()
        .unwrap();
    let projects = m.case.api.pool().snapshot(
        prism3d_snapshots::Config {
            namespace: project_service::PROJECTS_OWNER.into(),
            directory: root.path().canonicalize().unwrap(),
            requirements: vec![ExternalRequirement::Data(Uuid::new_v4().into())],
        },
        Some(cut.lineage),
    );
    let key = cut.key;
    let report = projects
        .port
        .capture(&projects.grant(key, OwnerAction::Capture), key)
        .await
        .unwrap();
    assert_eq!(report.objects.len(), 5);
    let mut reports = vec![report];
    for module in [Module::Host, Module::Storage, Module::Observations] {
        let mut peer = reports[0].clone();
        peer.image.owner = RegisteredOwner {
            module,
            namespace: Uuid::new_v4().into(),
        };
        peer.image.image.id = Uuid::new_v4().into();
        peer.objects.clear();
        reports.push(peer);
    }
    let roster = reports
        .iter()
        .map(|capture| capture.image.owner)
        .collect::<Vec<_>>();
    let release = Release {
        product: Product::Projects,
        build: ReleaseBuild([3; 32]),
    };
    CaptureSet::collect(Header { key, release }, &roster, reports)
        .unwrap()
        .pin_request()
        .clone()
}

async fn pin_source(m: &ManagedMove) -> (Arc<Cut>, ObjectPin) {
    let key = SnapshotKey {
        history: History {
            installation: Uuid::new_v4().into(),
            timeline: Uuid::new_v4().into(),
        },
        id: Uuid::new_v4().into(),
    };
    let cut = Arc::new(Cut {
        key,
        lineage: m.registry.installation().await.unwrap().lineage,
    });
    let request = inventory(m, &cut).await;
    let (issuer, access) = bind_scope();
    let snapshots = m.registry.snapshots(access, cut.clone());
    let grant = issuer.issue(StorageScope::Pin(request.clone()));
    let pins = snapshots.pin(&grant, &request).await.unwrap();
    let hash: [u8; 32] = Sha256::digest(fixture()).into();
    let pin = pins
        .objects
        .into_iter()
        .find(|pin| pin.version.reference.content.sha256 == hash)
        .unwrap();
    assert_eq!(pin.location, m.source);
    (cut, pin)
}

#[tokio::test]
async fn snapshot_and_admitted_reader_survive_switch_restart_and_logical_release() {
    let mut m = ManagedMove::start().await;
    m.approve(PRESSURE).await;
    let (cut, pin) = pin_source(&m).await;
    let key = cut.key;
    let (owner, access) = bind_owner(pin.version.owner);
    let source = m.registry.owned_objects(access);
    let range = ByteRange {
        offset: 0,
        length: pin.version.reference.content.bytes,
    };
    let mut admitted = source
        .open_range(&owner, pin.version.reference, range)
        .await
        .unwrap();
    assert_eq!(
        m.tiers().run_once(m.project(), UNIX_EPOCH).await,
        Ok(Outcome::Switched)
    );
    m.restart().await;
    owner_sql!(
        m.case.api.pool(),
        sqlx::query("update project_storage_cleanup set due_at='2000-01-01T00:00:00.000000Z'"),
        execute
    )
    .unwrap();
    m.case.api.cleanup.pass().await;
    assert_eq!(
        source
            .open_range(&owner, pin.version.reference, range)
            .await
            .err(),
        Some(StorageError::Missing)
    );
    let mut original = Vec::new();
    let mut block = [0; 256];
    loop {
        let n = admitted.read(&mut block).await.unwrap();
        if n == 0 {
            break;
        }
        original.extend_from_slice(&block[..n]);
    }
    assert_eq!(original, fixture());
    drop(admitted);
    let (issuer, access) = bind_scope();
    let restarted = m.registry.snapshots(access, cut);
    let open = issuer.issue(StorageScope::Open { key, pin });
    let mut reader = restarted.open_object(&open, key, pin).await.unwrap();
    let mut saved = Vec::new();
    let mut buffer = [0; 1024];
    loop {
        let n = reader.read(&mut buffer).await.unwrap();
        if n == 0 {
            break;
        }
        saved.extend_from_slice(&buffer[..n]);
    }
    assert_eq!(saved, fixture());
    restarted
        .release(&issuer.issue(StorageScope::Release(key)), key)
        .await
        .unwrap();
    assert_eq!(m.charges().await, (5 * 4096, 0));
}
