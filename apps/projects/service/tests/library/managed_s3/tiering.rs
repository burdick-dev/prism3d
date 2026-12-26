use std::time::SystemTime;

use prism3d_storage::registry::{TierPreview, TierTrigger};
use project_service::ProjectTierOutcome;

use super::*;
use crate::moves::managed::save_policy;
use crate::revisions::{Library, uuid};

const EDIT: (&str, &str) = ("Metadata/edit.config", "<edit/>");
const MARKER: &str = ".prism3d-storage-v1";

fn edited_archive(first: &[u8]) -> Vec<u8> {
    let mut zip = ZipWriter::new_append(Cursor::new(first.to_vec())).unwrap();
    zip.set_comment("Only the exact original retains this comment")
        .unwrap();
    zip.start_file(EDIT.0, SimpleFileOptions::default())
        .unwrap();
    zip.write_all(EDIT.1.as_bytes()).unwrap();
    zip.finish().unwrap().into_inner()
}

async fn replace_destination_marker(storage: &Rustfs) -> ByteStream {
    let marker = storage
        .s3
        .get_object()
        .bucket(&storage.bucket)
        .key(MARKER)
        .send()
        .await
        .unwrap()
        .body
        .collect()
        .await
        .unwrap()
        .into_bytes();
    let foreign = Uuid::nil().to_string().into_bytes();
    overwrite_blob(storage, MARKER, ByteStream::from(foreign)).await;
    ByteStream::from(marker)
}

async fn detail(case: &Library) -> Value {
    let path = format!("/{}", case.id);
    response_json(case.api.get(&path, Some(case.writer)).await, 200).await
}

async fn assert_history(case: &Library, before: &Value, first: &[u8], edited: &[u8]) {
    let after = case.files(case.writer).await;
    assert_eq!(after["files"], before["files"]);
    assert_eq!(after["models"], before["models"]);
    let revisions = &after["files"][0]["revisions"];
    let mut edited_parts = PARTS.to_vec();
    edited_parts.push(EDIT);
    for (revision, bytes, parts) in [
        (&revisions[0], first, PARTS),
        (&revisions[1], edited, edited_parts.as_slice()),
    ] {
        let path = format!("/{}/revisions/{}", case.id, uuid(&revision["id"]));
        let writer = Some(case.writer);
        let original = case.api.get(&format!("{path}/original"), writer).await;
        assert_eq!(original.status(), 200);
        assert_eq!(original.bytes().await.unwrap(), bytes);
        let rebuilt = case.api.get(&format!("{path}/download"), writer).await;
        assert_parts(rebuilt, parts).await;
    }
}

#[tokio::test]
async fn approved_tiering_retries_a_wrong_rustfs_destination_and_switches_the_whole_project() {
    let f = Fixture::start().await;
    let first = fixture();
    let upload = local::upload(Uuid::new_v4(), f.local, FILE_NAME, &first);
    let imported = response_json(local::send(&f.api, f.writer, upload).await, 201).await;
    let case = Library {
        id: project_id(&imported),
        api: f.api,
        writer: f.writer,
        imported,
    };
    let edited = edited_archive(&first);
    let parent = uuid(&case.imported["revision_id"]);
    let save = revisions::upload(Uuid::new_v4(), FILE_NAME, &edited, Some(parent));
    let child = case.save(save, 201).await;
    let before = case.files(case.writer).await;
    let history = &before["files"][0]["revisions"];
    assert_eq!(history.as_array().unwrap().len(), 2);
    assert_eq!(uuid(&history[0]["id"]), parent);
    assert_eq!(history[1]["id"], child["revision_id"]);
    assert_eq!(uuid(&history[1]["parent_revision_id"]), parent);

    let tiers = case.api.staging.tiering().unwrap();
    let trigger = TierTrigger::Age(Duration::from_hours(24));
    let policy = save_policy(&f.registry, f.local, f.location, trigger).await;
    let binding = uuid(&case.imported["location_revision"]);
    let approved = tiers
        .approve(case.writer, case.id, binding, None, policy)
        .await
        .unwrap();
    assert_eq!(approved.policy, policy);
    let now = SystemTime::UNIX_EPOCH + Duration::from_secs(4_102_444_800); // 2100-01-01
    // Two originals, four distinct shared parts and the edit unique to the child.
    assert_eq!(
        tiers.preview(case.writer, case.id, now).await.unwrap(),
        TierPreview::WouldMove {
            destination: f.location.into(),
            versions: 7,
            charge_bytes: 7 * 4096,
        }
    );

    // A successful preview must not authorize a switch to a replaced bucket.
    let marker = replace_destination_marker(&f.storage).await;
    assert!(matches!(
        tiers.run_once(case.id, now).await.unwrap(),
        ProjectTierOutcome::Blocked {
            reason: StorageError::WrongRoot,
            ..
        }
    ));
    let blocked = detail(&case).await;
    assert_eq!(uuid(&blocked["location_id"]), f.local);
    assert_eq!(uuid(&blocked["location_revision"]), binding);
    assert_history(&case, &before, &first, &edited).await;

    overwrite_blob(&f.storage, MARKER, marker).await;
    assert!(matches!(
        tiers.run_once(case.id, now).await.unwrap(),
        ProjectTierOutcome::Switched
    ));
    // No read of a retained revision may depend on the old local copy.
    tokio::task::spawn_blocking(move || f.root.close())
        .await
        .unwrap()
        .unwrap();
    let moved = detail(&case).await;
    assert_eq!(project_id(&moved), case.id);
    assert_eq!(uuid(&moved["location_id"]), f.location);
    assert_ne!(uuid(&moved["location_revision"]), binding);
    assert_eq!(uuid(&moved["revision_id"]), parent);
    assert_history(&case, &before, &first, &edited).await;
}
