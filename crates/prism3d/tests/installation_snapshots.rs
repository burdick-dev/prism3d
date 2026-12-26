//! The Workshop handoff, not a packaged deployment. Only Observations lacks
//! a real owner; its test archive still uses Storage's real publication port.
#![cfg(any(target_os = "linux", target_os = "macos"))]

mod common;
#[path = "production_queue/fixture.rs"]
mod fixture;
#[path = "installation_snapshots/observations.rs"]
mod observations;
#[path = "installation_snapshots/recovery.rs"]
mod recovery;
#[path = "installation_snapshots/retirement.rs"]
mod retirement;
#[path = "installation_snapshots/witness.rs"]
mod witness;
#[path = "installation_snapshots/workshop.rs"]
mod workshop;

use std::collections::HashSet;

use printer_service::database::Engine;
use prism3d_contracts::snapshots_v1::{
    Artifact, DatabaseFormat, ExternalRequirement, HandoffAction, Header, InstallationSnapshots,
    Manifest, Module, ObjectPin, OwnerImage, OwnerVersion, SchemaVersion, SnapshotBytes,
    SnapshotError, Status,
};
use prism3d_contracts::storage::objects_v1::Content;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{SqlitePool, sqlite::SqliteConnectOptions};
use uuid::Uuid;

use workshop::{Client, RELEASE, Workshop, point};

#[tokio::test]
async fn a_mixed_workshop_reopens_one_cut_after_queue_inventory_and_archive_writes() {
    let workshop = Workshop::new().await;
    let first = workshop.connect();
    let stale = first.grant(HandoffAction::Status);
    let manifest = capture_during_writes(&workshop, &first).await;
    drop(first);

    // Rebind every port, not just the caller. Reconcile the same point even
    // though ordinary access to its archived object has since been released.
    let client = workshop.connect();
    assert_eq!(
        client.port.status(&stale, point()).await,
        Err(SnapshotError::Forbidden)
    );
    let retry = client.grant(HandoffAction::Request);
    assert_eq!(
        client.port.request(&retry, point()).await,
        Ok(Status::Ready(manifest.clone()))
    );
    check_manifest(&manifest, workshop.archive.pin);
    let pin = manifest.objects().next().unwrap();
    check_images(&client, &manifest, workshop.machines.pool.engine(), pin).await;

    let artifact = Artifact::Object(pin);
    let reader = client.open(artifact).await.unwrap();
    let release = client.grant(HandoffAction::Release);
    client.port.release(&release, point()).await.unwrap();
    assert_eq!(copy(reader).await, observations::ARCHIVE);
    assert_eq!(
        client.open(artifact).await.err(),
        Some(SnapshotError::Released)
    );
    let mut staged = tokio::fs::read_dir(workshop.images.path()).await.unwrap();
    assert!(staged.next_entry().await.unwrap().is_none());
    drop(client);

    let restarted = workshop.connect();
    let release = restarted.grant(HandoffAction::Release);
    restarted.port.release(&release, point()).await.unwrap();
    let request = restarted.grant(HandoffAction::Request);
    assert_eq!(
        restarted.port.request(&request, point()).await,
        Ok(Status::Released)
    );
}

async fn capture_during_writes(workshop: &Workshop, client: &Client) -> Box<Manifest> {
    let grant = client.grant(HandoffAction::Request);
    let request = client.port.request(&grant, point());
    tokio::pin!(request);
    tokio::select! {
        result = &mut request => panic!("capture ended before Observations: {result:?}"),
        () = workshop.archive.entered.notified() => (),
    }
    let status = client.grant(HandoffAction::Status);
    assert_eq!(
        client.port.status(&status, point()).await,
        Ok(Status::Capturing)
    );
    let admission = workshop.installation.writer(point().history);
    tokio::pin!(admission);
    assert!(futures::poll!(&mut admission).is_pending());
    let write = async {
        let _guard = admission.await.unwrap();
        workshop.change_live_data().await;
    };
    workshop.archive.resume.notify_one();
    let (result, ()) = tokio::join!(request, write);
    let status = result.unwrap();
    let Status::Ready(manifest) = status else {
        panic!("expected a complete cut, got {status:?}");
    };
    manifest
}

fn check_manifest(manifest: &Manifest, pin: ObjectPin) {
    assert_eq!(manifest.version(), 1);
    assert_eq!(
        manifest.header(),
        Header {
            key: point(),
            release: RELEASE
        }
    );
    assert_eq!(manifest.objects().collect::<Vec<_>>(), [pin]);
    assert_eq!(
        pin.version.reference.content,
        content(observations::ARCHIVE)
    );
    assert_eq!(
        manifest.requirements().collect::<HashSet<_>>(),
        HashSet::from([
            ExternalRequirement::Key(Uuid::from_u128(81).into()),
            ExternalRequirement::Data(Uuid::from_u128(82).into()),
        ])
    );
}

async fn check_images(client: &Client, manifest: &Manifest, machines: Engine, pin: ObjectPin) {
    use DatabaseFormat::{PostgresExport, SqliteOnlineBackup};
    let (machine_group, other_group) = match machines {
        Engine::Postgres => (PostgresExport, SqliteOnlineBackup),
        Engine::Sqlite => (SqliteOnlineBackup, PostgresExport),
    };
    // These are durable managed-object namespaces, not the candidate IDs
    // passed to the Machines and Projects adapters at registration.
    let printers = 0x9eb4_a214_7070_4fa8_85a2_d71d_92d9_c7ef;
    let projects = 0x76ca_b827_5675_4551_9617_dc12_39e0_dd6f;
    let expected = [
        (Module::Host, 1, 3, other_group),
        (Module::Storage, 2, 14, other_group),
        (Module::Observations, 3, 1, SqliteOnlineBackup),
        (Module::Production, 4, 1, machine_group),
        (Module::Filament, 5, 2, other_group),
        (Module::Machines, printers, 5, machine_group),
        (Module::Projects, projects, 3, machine_group),
    ];
    assert_eq!(manifest.images().len(), expected.len());
    let mut ids = HashSet::new();
    for (module, namespace, schema, format) in expected {
        let image = *manifest
            .images()
            .iter()
            .find(|i| i.owner.module == module)
            .unwrap();
        assert_eq!(image.owner.namespace, Uuid::from_u128(namespace).into());
        assert_eq!(image.image.owner_version, OwnerVersion(1));
        assert_eq!(
            image.image.schema_version,
            SchemaVersion(schema),
            "{module:?}"
        );
        assert_eq!(image.image.format, format, "{module:?}");
        assert!(ids.insert(image.image.id));
        let data = copy(client.open(Artifact::Image(image)).await.unwrap()).await;
        assert_eq!(content(&data), image.image.content);
        match format {
            SqliteOnlineBackup => check_sqlite(&data, image, pin).await,
            PostgresExport => check_postgres(&data, image, pin),
        }
    }
}

async fn check_sqlite(data: &[u8], image: OwnerImage, pin: ObjectPin) {
    // Open the tool's independent copy, never the owner's live WAL database.
    let file = tempfile::NamedTempFile::new().unwrap();
    tokio::fs::write(file.path(), data).await.unwrap();
    let options = SqliteConnectOptions::new().filename(file.path());
    let db = SqlitePool::connect_with(options).await.unwrap();
    check_schema(&db, image.image.schema_version).await;
    check_rows(&db, image.owner.module, pin).await;
    db.close().await;
}

async fn check_schema(db: &SqlitePool, schema: SchemaVersion) {
    let versions: Vec<i64> =
        sqlx::query_scalar("select version from _sqlx_migrations where success order by version")
            .fetch_all(db)
            .await
            .unwrap();
    assert_eq!(
        versions,
        (1..=i64::try_from(schema.0).unwrap()).collect::<Vec<_>>()
    );
}

async fn check_rows(db: &SqlitePool, module: Module, pin: ObjectPin) {
    let number = |sql: &'static str| sqlx::query_scalar::<_, i64>(sql).fetch_one(db);
    let id = |sql: &'static str| sqlx::query_scalar::<_, Uuid>(sql).fetch_one(db);
    let object = Uuid::from(pin.version.reference.object);
    match module {
        Module::Host => assert_eq!(
            id("select id from installation_snapshots").await.unwrap(),
            Uuid::from(point().id)
        ),
        Module::Storage => assert_eq!(
            id("select object_id from storage_writes where release_id is null")
                .await
                .unwrap(),
            object
        ),
        Module::Observations => {
            assert_eq!(id("select object from archives").await.unwrap(), object)
        }
        Module::Production => assert_eq!(
            number("select count(*) from plate_requests where copies = 5")
                .await
                .unwrap(),
            50
        ),
        Module::Filament => {
            assert_eq!(
                number("select revision from filament_inventory_history")
                    .await
                    .unwrap(),
                0
            )
        }
        Module::Machines => assert_eq!(
            number("select count(*) from print_recording_policy where threshold = 'first_flow'")
                .await
                .unwrap(),
            1
        ),
        Module::Projects => assert_eq!(
            number("select value from discover_check_attempt")
                .await
                .unwrap(),
            0
        ),
    }
}

fn check_postgres(data: &[u8], image: OwnerImage, pin: ObjectPin) {
    let rows: Vec<(String, Value)> = std::str::from_utf8(data)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    let row = |table: &str| &rows.iter().find(|(name, _)| name == table).unwrap().1;
    let mut versions: Vec<_> = rows
        .iter()
        .filter(|(name, value)| name == "_sqlx_migrations" && value["success"] == true)
        .map(|(_, value)| value["version"].as_u64().unwrap())
        .collect();
    versions.sort_unstable();
    assert_eq!(
        versions,
        (1..=image.image.schema_version.0).collect::<Vec<_>>()
    );
    match image.owner.module {
        Module::Host => assert_eq!(
            row("installation_snapshots")["id"],
            json!(Uuid::from(point().id))
        ),
        Module::Storage => {
            assert_eq!(
                row("storage_writes")["object_id"],
                json!(Uuid::from(pin.version.reference.object))
            );
            assert_eq!(row("storage_writes").get("release_id"), Some(&Value::Null));
        }
        Module::Production => {
            assert_eq!(
                rows.iter()
                    .filter(|(name, r)| name == "plate_requests" && r["copies"] == 5)
                    .count(),
                50
            );
            assert_eq!(
                row("plate_requests_position_seq"),
                &json!({"last_value": 51, "is_called": true})
            );
        }
        Module::Filament => assert_eq!(row("filament_inventory_history")["revision"], 0),
        Module::Machines => assert_eq!(row("print_recording_policy")["threshold"], "first_flow"),
        Module::Projects => assert_eq!(
            row("discover_check_attempt"),
            &json!({"last_value": 1, "is_called": false})
        ),
        Module::Observations => unreachable!("test archive is SQLite"),
    }
}

fn content(data: &[u8]) -> Content {
    Content {
        bytes: u64::try_from(data.len()).unwrap(),
        sha256: Sha256::digest(data).into(),
    }
}

async fn copy(mut reader: Box<dyn SnapshotBytes>) -> Vec<u8> {
    let mut data = Vec::new();
    let mut buffer = [0; 4096];
    loop {
        let n = reader.read(&mut buffer).await.unwrap();
        if n == 0 {
            return data;
        }
        data.extend_from_slice(&buffer[..n]);
    }
}
