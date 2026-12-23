use super::super::managed_s3::Fixture;
use super::*;

#[tokio::test]
async fn native_working_copy_edits_are_reviewed_on_a_fresh_enrolled_rustfs_bucket() {
    let fresh = Fixture::start().await;
    let writer = fresh.writer;
    let storage = &fresh.storage;
    let original = fixture();
    let upload = local::upload(Uuid::new_v4(), fresh.location, FILE_NAME, &original)
        .text("title", "Desk bracket");
    let imported = response_json(local::send(&fresh.api, writer, upload).await, 201).await;
    let case = Library {
        id: project_id(&imported),
        api: fresh.api,
        writer,
        imported,
    };
    let working = status(&case.api, case.id, writer).await;
    let directory = ready_directory(&working, &case.imported["location_id"]);
    let first_manifest = manifest(storage, directory).await;
    assert_eq!(first_manifest["project_id"], case.imported["id"]);
    let print = first_manifest["files"][0]["path"].as_str().unwrap();
    assert_eq!(object(storage, directory, print).await, original);

    let path = "Models/Café bracket.step";
    overwrite_blob(
        storage,
        &format!("{directory}/{path}"),
        ByteStream::from_static(b"draft"),
    )
    .await;
    let scan = case.settled_scan().await;
    let review = approval(&scan, "new", path);
    let reader = lineage::add_reader(&case).await;
    response_json(case.external(reader, SCAN, &json!({})).await, 404).await;
    response_json(case.external(reader, APPLY, &review).await, 404).await;
    assert_eq!(manifest(storage, directory).await, first_manifest);

    let saved = case.apply(&review).await;
    let next_manifest = manifest(storage, directory).await;
    assert!(
        next_manifest["generation"].as_i64().unwrap()
            > first_manifest["generation"].as_i64().unwrap()
    );
    let entry = file(&next_manifest, &saved["file_id"]);
    assert_eq!(entry["path"], path);
    assert_eq!(entry["revision_id"], saved["revision_id"]);
    assert_eq!(case.settled_scan().await["changes"], json!([]));

    overwrite_blob(
        storage,
        &format!("{directory}/{path}"),
        ByteStream::from_static(b"later"),
    )
    .await;
    let listing = case.files(writer).await;
    let exact = &file(&listing, &saved["file_id"])["revisions"][0];
    assert_external_revision(&case, exact, &saved, &Value::Null, b"draft").await;
    originals::assert_bytes(&case.api, writer, &case.imported, &original).await;
    assert_eq!(object(storage, directory, path).await, b"later");
}
