use chrono::DateTime;
use prism3d_contracts::observations::measurements_v1::{
    Capability, Finite, MeasurementWriter, Observation, Quality, Reading, Series, WriteOutcome,
    bind_producer,
};
use prism3d_contracts::snapshots_v1::{
    DatabaseFormat, History, Module, OwnerAction, OwnerImage, OwnerVersion, SchemaVersion,
    SnapshotError, SnapshotKey,
};
use prism3d_observations::{Observations, StartError};
use prism3d_snapshots::{Config, Participant};
use sqlx::{ConnectOptions, sqlite::SqliteConnectOptions};
use tempfile::TempDir;
use uuid::Uuid;

fn point() -> SnapshotKey {
    SnapshotKey {
        history: History {
            installation: Uuid::from_u128(1).into(),
            timeline: Uuid::from_u128(2).into(),
        },
        id: Uuid::from_u128(3).into(),
    }
}

fn private_directory() -> TempDir {
    let mut builder = tempfile::Builder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(std::fs::Permissions::from_mode(0o700));
    }
    builder.tempdir().unwrap()
}

fn participant(owner: &Observations, directory: &TempDir) -> Participant {
    owner.snapshot(Config {
        namespace: Uuid::from_u128(4).into(),
        directory: directory.path().canonicalize().unwrap(),
        requirements: Vec::new(),
    })
}

async fn capture(owner: &Participant, format: DatabaseFormat) -> OwnerImage {
    let key = point();
    let grant = owner.grant(key, OwnerAction::Capture);
    let other = SnapshotKey {
        id: Uuid::from_u128(11).into(),
        ..key
    };
    assert_eq!(
        owner.port.capture(&grant, other).await,
        Err(SnapshotError::Forbidden)
    );
    let report = owner.port.capture(&grant, key).await.unwrap();
    let image = report.image;
    assert_eq!(report.key, key);
    assert_eq!(image.owner, owner.owner);
    assert_eq!(image.owner.module, Module::Observations);
    assert_eq!(image.owner.namespace, Uuid::from_u128(4).into());
    assert_eq!(image.image.owner_version, OwnerVersion(1));
    assert_eq!(image.image.schema_version, SchemaVersion(1));
    assert_eq!(image.image.format, format);
    assert!(report.objects.is_empty());
    image
}

async fn captured_readings(owner: &Observations, format: DatabaseFormat) -> Vec<u8> {
    let series = Series {
        source: Uuid::from_u128(5).into(),
        generation: Uuid::from_u128(6).into(),
        device: Uuid::from_u128(7).into(),
        channel: Uuid::from_u128(8).into(),
        capability: Capability::Temperature,
    };
    owner
        .activate(series.source, None, series.generation)
        .await
        .unwrap();
    let (producer, access) = bind_producer(series);
    let writer = owner.writer(access);
    let sample = |id, seconds, value| Observation {
        series,
        id: Uuid::from_u128(id).into(),
        observed_at: DateTime::from_timestamp(seconds, 0).unwrap(),
        reading: Reading::Available {
            value: Finite::new(value).unwrap(),
            target: None,
            quality: Quality::Measured,
        },
    };
    assert_eq!(
        writer.submit(&producer, sample(9, 100, 21.5)).await,
        Ok(WriteOutcome::Committed)
    );

    let directory = private_directory();
    let first = participant(owner, &directory);
    let image = capture(&first, format).await;
    assert_eq!(
        writer.submit(&producer, sample(10, 101, 25.0)).await,
        Ok(WriteOutcome::Committed)
    );

    let key = point();
    let stale = first.grant(key, OwnerAction::Open(image));
    drop(first);
    let rebound = participant(owner, &directory);
    assert_eq!(
        rebound.port.open_image(&stale, key, image).await.err(),
        Some(SnapshotError::Forbidden)
    );
    // Retrying capture must not replace the sealed cut with the later reading.
    let retry = rebound.grant(key, OwnerAction::Capture);
    assert_eq!(
        rebound.port.capture(&retry, key).await,
        Err(SnapshotError::ExportFailed)
    );
    copy_and_release(&rebound, image).await
}

async fn copy_and_release(owner: &Participant, image: OwnerImage) -> Vec<u8> {
    let key = point();
    let open = owner.grant(key, OwnerAction::Open(image));
    assert_eq!(
        owner.port.release(&open, key).await,
        Err(SnapshotError::Forbidden)
    );
    let mut reader = owner.port.open_image(&open, key, image).await.unwrap();
    let release = owner.grant(key, OwnerAction::Release);
    owner.port.release(&release, key).await.unwrap();
    owner.port.release(&release, key).await.unwrap();
    assert_eq!(
        owner.port.open_image(&open, key, image).await.err(),
        Some(SnapshotError::Unverified)
    );
    let mut bytes = Vec::new();
    let mut buffer = [0; 4096];
    loop {
        let n = reader.read(&mut buffer).await.unwrap();
        if n == 0 {
            break;
        }
        bytes.extend_from_slice(&buffer[..n]);
    }
    assert_eq!(
        u64::try_from(bytes.len()).unwrap(),
        image.image.content.bytes
    );
    bytes
}

#[tokio::test]
async fn sqlite_private_backup_keeps_only_the_reading_at_capture() {
    let db = tempfile::tempdir().unwrap();
    let path = db.path().join("live.db");
    let owner = Observations::sqlite(&path, point().history).await.unwrap();
    let bytes = captured_readings(&owner, DatabaseFormat::SqliteOnlineBackup).await;
    let copy = db.path().join("copy.db");
    tokio::fs::write(&copy, bytes).await.unwrap();
    // The deployment identified this as an older restore and rotated the
    // timeline. Reopening it must not silently admit the previous history.
    let rotated = History {
        timeline: Uuid::from_u128(12).into(),
        ..point().history
    };
    assert!(matches!(
        Observations::sqlite(&copy, rotated).await,
        Err(StartError::DifferentHistory)
    ));
    for (file, expected) in [(copy, vec![21.5]), (path, vec![21.5, 25.0])] {
        let mut conn = SqliteConnectOptions::new()
            .filename(file)
            .read_only(true)
            .connect()
            .await
            .unwrap();
        let values: Vec<f64> = sqlx::query_scalar("select value from observations order by value")
            .fetch_all(&mut conn)
            .await
            .unwrap();
        assert_eq!(values, expected);
    }
}

#[tokio::test]
async fn postgres_private_export_keeps_only_the_reading_at_capture() {
    let db = test_support::postgres().await;
    let owner = Observations::postgres(&db.url, point().history)
        .await
        .unwrap();
    let bytes = captured_readings(&owner, DatabaseFormat::PostgresExport).await;
    let values: Vec<_> = std::str::from_utf8(&bytes)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str::<(String, serde_json::Value)>(line).unwrap())
        .filter(|(name, _)| name == "observations")
        .map(|(_, row)| row["value"].as_f64().unwrap())
        .collect();
    assert_eq!(values, [21.5]);
    let live: Vec<f64> = sqlx::query_scalar("select value from observations order by value")
        .fetch_all(&db.pool)
        .await
        .unwrap();
    assert_eq!(live, [21.5, 25.0]);
}

async fn refuses_incomplete_export(owner: &Observations) {
    let directory = private_directory();
    let owner = participant(owner, &directory);
    let capture = owner.grant(point(), OwnerAction::Capture);
    assert_eq!(
        owner.port.capture(&capture, point()).await,
        Err(SnapshotError::ExportFailed)
    );
    let release = owner.grant(point(), OwnerAction::Release);
    owner.port.release(&release, point()).await.unwrap();
    let mut staged = tokio::fs::read_dir(directory.path()).await.unwrap();
    assert!(staged.next_entry().await.unwrap().is_none());
}

#[tokio::test]
async fn sqlite_refuses_to_export_without_the_observations_table() {
    let db = tempfile::tempdir().unwrap();
    let path = db.path().join("live.db");
    let owner = Observations::sqlite(&path, point().history).await.unwrap();
    let mut conn = SqliteConnectOptions::new()
        .filename(path)
        .connect()
        .await
        .unwrap();
    sqlx::query("alter table observations rename to unexpected")
        .execute(&mut conn)
        .await
        .unwrap();
    refuses_incomplete_export(&owner).await;
}

#[tokio::test]
async fn postgres_refuses_to_export_without_the_observations_table() {
    let db = test_support::postgres().await;
    let owner = Observations::postgres(&db.url, point().history)
        .await
        .unwrap();
    sqlx::query("alter table observations rename to unexpected")
        .execute(&db.pool)
        .await
        .unwrap();
    refuses_incomplete_export(&owner).await;
}

#[tokio::test]
async fn postgres_rejects_a_divergent_image_instead_of_reporting_no_archives() {
    let db = test_support::postgres().await;
    let owner = Observations::postgres(&db.url, point().history)
        .await
        .unwrap();
    sqlx::query("update observation_owner set timeline = $1")
        .bind(Uuid::from_u128(99))
        .execute(&db.pool)
        .await
        .unwrap();
    let directory = private_directory();
    let participant = participant(&owner, &directory);
    let grant = participant.grant(point(), OwnerAction::Capture);
    assert_eq!(
        participant.port.capture(&grant, point()).await,
        Err(SnapshotError::Diverged)
    );
}
