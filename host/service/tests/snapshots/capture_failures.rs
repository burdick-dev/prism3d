use std::fs;

use prism3d_contracts::snapshots_v1::{CaptureFailure, SnapshotError, Status};
use prism3d_contracts::storage::objects_v1::StorageError;

use super::fixture::{Fixture, id};

#[tokio::test]
async fn a_refused_cut_cannot_be_retried_after_the_writer_finishes() {
    let fixture = Fixture::new().await;
    let writer = fixture.writers.read().await;
    let client = fixture.connect();
    let failure = Status::Failed(CaptureFailure::Interrupted);
    assert_eq!(client.request().await, Ok(failure.clone()));
    drop(writer);
    drop(client);

    let restarted = fixture.connect();
    assert_eq!(restarted.request().await, Ok(failure));
    restarted.release().await.unwrap();
    assert_eq!(restarted.status().await, Ok(Status::Released));
}

#[tokio::test]
async fn losing_the_host_journal_before_pin_acquisition_leaves_no_storage_claim() {
    let fixture = Fixture::new().await;
    fixture.publish().await;
    fixture.pause();
    let client = fixture.connect();
    let interrupt = async {
        fixture.entered().await;
        fixture.erase_journal().await;
        fixture.resume();
    };
    let (result, ()) = tokio::join!(client.request(), interrupt);
    assert_eq!(result, Err(SnapshotError::Uncertain));
    assert_eq!(client.request().await, Err(SnapshotError::Uncertain));
    let claims: i64 = sqlx::query_scalar("select count(*) from storage_snapshot_sets")
        .fetch_one(&fixture.storage)
        .await
        .unwrap();
    assert_eq!(claims, 0);
}

#[tokio::test]
async fn an_offline_backing_stays_failed_after_the_exact_bytes_return() {
    let fixture = Fixture::new().await;
    fixture.publish().await;
    let offline = tempfile::tempdir().unwrap();
    let moved = offline.path().join("primary");
    fs::rename(fixture.root.path(), &moved).unwrap();
    let client = fixture.connect();
    let result = client.request().await;
    fs::rename(moved, fixture.root.path()).unwrap();

    let failure = Status::Failed(CaptureFailure::Storage(StorageError::Unavailable));
    assert_eq!(result, Ok(failure.clone()));
    assert_eq!(client.request().await, Ok(failure));
    client.release().await.unwrap();
    assert_eq!(client.status().await, Ok(Status::Released));
}

#[tokio::test]
async fn an_unreachable_pin_journal_cannot_confirm_capture_or_release() {
    let fixture = Fixture::new().await;
    // Keep the installation identity readable but fail the pin claim itself.
    sqlx::query("alter table storage_snapshot_sets rename to offline_sets")
        .execute(&fixture.storage)
        .await
        .unwrap();
    let client = fixture.connect();
    assert_eq!(
        client.request().await,
        Ok(Status::Failed(CaptureFailure::Interrupted))
    );
    assert_eq!(client.release().await, Err(SnapshotError::Uncertain));
    assert_eq!(client.status().await, Ok(Status::Releasing));
}

#[tokio::test]
async fn a_damaged_image_before_publication_keeps_pins_until_explicit_release() {
    let fixture = Fixture::new().await;
    fixture.publish().await;
    fixture.pause();
    let client = fixture.connect();
    let corrupt = async {
        // Host has staged its image; Observations has not returned its report.
        fixture.entered().await;
        fixture.corrupt_image();
        fixture.resume();
    };
    let (result, ()) = tokio::join!(client.request(), corrupt);
    let failure = Status::Failed(CaptureFailure::OwnerExportFailed(id(1).into()));
    assert_eq!(result, Ok(failure.clone()));
    let pins = async || -> i64 {
        sqlx::query_scalar("select count(*) from storage_snapshot_pins")
            .fetch_one(&fixture.storage)
            .await
            .unwrap()
    };
    assert_eq!(pins().await, 1);
    drop(client);
    let restarted = fixture.connect();
    assert_eq!(restarted.request().await, Ok(failure));
    restarted.release().await.unwrap();
    assert_eq!(pins().await, 0);
}
