use prism3d_storage::registry::LocalRegistry;
use sqlx::sqlite::SqlitePoolOptions;

use super::*;

async fn start() -> (Library, tempfile::TempDir, PathBuf) {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .unwrap();
    let registry = Arc::new(
        LocalRegistry::sqlite(pool, [("workshop".into(), root.clone())].into())
            .await
            .unwrap(),
    );
    let location = registry.register("workshop", "Local").await.unwrap().id;
    let managed =
        project_service::ManagedStorage::from_registry(Uuid::new_v4(), registry, location);
    let api = Api::start(Config::default().with_managed_storage(managed)).await;
    let writer = Uuid::new_v4();
    let upload = local::upload(Uuid::new_v4(), location.into(), FILE_NAME, &fixture())
        .text("title", "Desk bracket");
    let imported = response_json(local::send(&api, writer, upload).await, 201).await;
    let id = project_id(&imported);
    let case = Library {
        api,
        writer,
        id,
        imported,
    };
    let working = status(&case.api, case.id, writer).await;
    let working = root.join(ready_directory(&working, &case.imported["location_id"]));
    (case, temp, working)
}

#[tokio::test]
async fn a_fresh_managed_root_publishes_native_copies_and_only_a_writer_can_accept_edits() {
    let (case, _temp, directory) = start().await;
    let manifest = disk_manifest(&directory).await;
    assert_eq!(manifest["project_id"], case.imported["id"]);
    let plate = manifest["files"][0]["path"].as_str().unwrap();
    assert_eq!(fs::read(directory.join(plate)).await.unwrap(), fixture());
    let path = "Models/bracket.step";
    fs::create_dir_all(directory.join("Models")).await.unwrap();
    write_settled(&directory.join(path), b"draft").await;
    let add = approval(&case.settled_scan().await, "new", path);
    let reader = lineage::add_reader(&case).await;
    response_json(case.external(reader, SCAN, &json!({})).await, 404).await;
    response_json(case.external(reader, APPLY, &add).await, 404).await;
    assert_eq!(disk_manifest(&directory).await, manifest);
    let first = case.apply(&add).await;

    write_settled(&directory.join(path), b"edited").await;
    let edit = approval(&case.settled_scan().await, "modified", path);
    let second = case.apply(&edit).await;
    let published = disk_manifest(&directory).await;
    assert_eq!(
        file(&published, &first["file_id"])["revision_id"],
        second["revision_id"]
    );
    let listing = case.files(case.writer).await;
    let history = file(&listing, &first["file_id"])["revisions"]
        .as_array()
        .unwrap();
    assert_eq!(history.len(), 2);
    assert_external_revision(&case, &history[0], &first, &Value::Null, b"draft").await;
    assert_external_revision(
        &case,
        &history[1],
        &second,
        &first["revision_id"],
        b"edited",
    )
    .await;
    assert_eq!(fs::read(directory.join(path)).await.unwrap(), b"edited");
    assert_eq!(case.settled_scan().await["changes"], json!([]));
}
