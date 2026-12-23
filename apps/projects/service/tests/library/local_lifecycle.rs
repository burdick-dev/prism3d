use super::local::{location, send, upload};
use super::revisions::{Library, uuid};
use super::*;
use reqwest::Method;

const NAME: &str = "bracket.step";
const ORIGINAL: &[u8] = b"ISO-10303-21;\r\n/* bracket */\r\nEND-ISO-10303-21;\r\n";
const EDIT: &[u8] = b"ISO-10303-21;\n/* wider bracket */\nEND-ISO-10303-21;\n";

#[tokio::test]
async fn local_retry_recovers_the_moved_project_after_its_original_location_is_removed() {
    let storage = Rustfs::start().await;
    let mut case = moves::LibraryMove::start(&storage, &storage.server.endpoint).await;
    let id = Uuid::new_v4();
    let archive = uuid(&case.archive);
    let selection = || upload(id, archive, NAME, ORIGINAL);
    let created = response_json(send(&case.api, case.writer, selection()).await, 201).await;
    let destination = case.project["location_id"].clone();
    case.project = created;
    let moved = case
        .move_to(case.writer, &case.project, &destination, 200)
        .await;
    let settings = settings::read(&case.api, case.writer).await;
    let remove = json!({"action":"remove","id":case.archive,"revision":settings["revision"]});
    settings::save(&case.api, Some(case.writer), remove, 200).await;
    let retry = send(&case.api, case.writer, selection()).await;
    assert_eq!(response_json(retry, 200).await, moved);
}

async fn revised_step(config: Config) -> (Library, Value) {
    let api = Api::start(config).await;
    let writer = Uuid::new_v4();
    let form = upload(Uuid::new_v4(), location(&api, writer).await, NAME, ORIGINAL);
    let imported = response_json(send(&api, writer, form).await, 201).await;
    assert_eq!(imported["kind"], "exchange");
    assert_eq!(imported.get("source_url"), Some(&Value::Null));
    let case = Library {
        id: project_id(&imported),
        api,
        writer,
        imported,
    };
    let parent = uuid(&case.imported["revision_id"]);
    let edit = revisions::upload(Uuid::new_v4(), NAME, EDIT, Some(parent));
    let saved = case.save(edit, 201).await;
    (case, saved)
}

#[tokio::test]
async fn a_snapshot_restores_the_local_design_and_its_edit_without_a_listing() {
    let storage = Rustfs::start().await;
    let (case, saved) = revised_step(storage.config()).await;
    let writer = case.writer;
    let history = case.files(writer).await;
    assert_eq!(history["files"].as_array().unwrap().len(), 1);
    assert_eq!(history["files"][0]["id"], saved["file_id"]);
    let capture = json!({
        "request_id": Uuid::new_v4(), "generation": history["generation"],
        "name": "Wider bracket", "release": false
    });
    let request = case.json_request(writer, Method::POST, "snapshots", capture);
    let summary = response_json(request.send().await.unwrap(), 201).await;
    let path = format!("snapshots/{}", uuid(&summary["id"]));
    let detail = format!("/{}/{path}", case.id);
    let frozen = response_json(case.api.get(&detail, Some(writer)).await, 200).await;
    assert_eq!(frozen.get("source_url"), Some(&Value::Null));
    assert_eq!(frozen["files"][0]["revision_id"], saved["revision_id"]);
    let root = &frozen["dependencies"][0];
    assert_eq!(root["revision_id"], case.imported["revision_id"]);
    assert_eq!(root["origin"], "own_design");
    assert_eq!(
        frozen["files"][0]["parent_revision_id"],
        root["revision_id"]
    );

    let restore = json!({
        "request_id": Uuid::new_v4(), "title": "Bracket copy",
        "location_revision": case.imported["location_revision"]
    });
    let request = case.json_request(writer, Method::POST, &format!("{path}/restore"), restore);
    let receipt = response_json(request.send().await.unwrap(), 201).await;
    let copy = uuid(&receipt["project_id"]);
    assert_ne!(copy, case.id);
    let detail = case.api.get(&format!("/{copy}"), Some(writer)).await;
    let project = response_json(detail, 200).await;
    assert_eq!(project["kind"], "exchange");
    assert_eq!(project.get("source_url"), Some(&Value::Null));
    let files = case.api.get(&format!("/{copy}/files"), Some(writer)).await;
    let restored = response_json(files, 200).await;
    let revisions = restored["files"][0]["revisions"].as_array().unwrap();
    assert_eq!(revisions.len(), 2);
    assert_eq!(revisions[0]["origin"], "own_design");
    assert_ne!(revisions[0]["id"], root["revision_id"]);
    assert_eq!(revisions[1]["parent_revision_id"], revisions[0]["id"]);
    for (revision, bytes) in revisions.iter().zip([ORIGINAL, EDIT]) {
        let path = format!("/{copy}/revisions/{}/download", uuid(&revision["id"]));
        let response = case.api.get(&path, Some(writer)).await;
        assert_eq!(response.status(), 200);
        assert_eq!(response.bytes().await.unwrap(), bytes);
    }
}

#[tokio::test]
async fn both_step_revisions_survive_a_round_trip_through_filesystem_storage() {
    let storage = Rustfs::start().await;
    let root = tempfile::tempdir().unwrap();
    let roots = json!({"Archive": root.path().canonicalize().unwrap()});
    let config = storage.config_with_roots(&storage.server.endpoint, roots);
    let (case, saved) = revised_step(config).await;
    let writer = case.writer;
    let settings = settings::read(&case.api, writer).await;
    let add = json!({
        "action": "add_filesystem", "name": "Archive", "root": "Archive",
        "revision": settings["revision"]
    });
    let updated = settings::save(&case.api, Some(writer), add, 200).await;
    let case = moves::LibraryMove {
        api: case.api,
        writer,
        project: case.imported,
        archive: updated["locations"][1]["id"].clone(),
        root,
    };
    let archived = case
        .move_to(writer, &case.project, &case.archive, 200)
        .await;
    assert_eq!(archived["location_id"], case.archive);
    // A read from the old bucket must not hide an incomplete move.
    for bytes in [ORIGINAL, EDIT] {
        storage
            .s3
            .delete_object()
            .bucket(&storage.bucket)
            .key(blob_key(bytes))
            .send()
            .await
            .unwrap();
    }
    assert_downloads(&case, &saved).await;
    let source = &case.project["location_id"];
    let returned = case.move_to(writer, &archived, source, 200).await;
    assert_eq!(returned["location_id"], *source);
    assert_eq!(returned["kind"], "exchange");
    assert_eq!(returned.get("source_url"), Some(&Value::Null));
    assert_downloads(&case, &saved).await;
}

async fn assert_downloads(case: &moves::LibraryMove, saved: &Value) {
    for (receipt, expected) in [(&case.project, ORIGINAL), (saved, EDIT)] {
        let response = case.step_download(receipt).await;
        assert_eq!(response.status(), 200);
        assert_eq!(response.bytes().await.unwrap(), expected);
    }
}
