use super::revisions::{Library, upload, uuid};
use super::*;
use reqwest::Method;
use sha2::{Digest, Sha256};

pub(super) async fn snapshot(api: &Api, project: Uuid, writer: Uuid) -> Uuid {
    let history = api.get(&format!("/{project}/files"), Some(writer)).await;
    let generation = &response_json(history, 200).await["generation"];
    let created = api
        .project_request(Method::POST, project, "snapshots")
        .header("X-Prism3D-Profile", writer.to_string())
        .json(&json!({
            "request_id": Uuid::new_v4(), "generation": generation,
            "name": "Test", "description": null, "release": false
        }))
        .send()
        .await
        .unwrap();
    uuid(&response_json(created, 201).await["id"])
}

fn download(project: Uuid, snapshot: Uuid) -> String {
    format!("/{project}/snapshots/{snapshot}/download")
}

type Archive = ZipArchive<Cursor<Vec<u8>>>;

pub(super) async fn unpack(response: Response) -> (Value, Archive) {
    assert_eq!(response.status(), 200);
    let headers = response.headers();
    assert_eq!(headers["content-type"], "application/zip");
    assert_eq!(headers["cache-control"], "private, no-store");
    assert_eq!(headers["x-content-type-options"], "nosniff");
    let disposition = headers["content-disposition"].clone();
    let size = response.content_length().unwrap();
    let bytes = response.bytes().await.unwrap();
    assert_eq!(size, bytes.len() as u64);
    let mut zip = ZipArchive::new(Cursor::new(bytes.to_vec())).unwrap();
    let detail: Value = serde_json::from_reader(zip.by_name("project.json").unwrap()).unwrap();
    // Browsers save the download under this name.
    let name = format!("snapshot-{}.zip", detail["id"].as_str().unwrap());
    assert_eq!(disposition, format!("attachment; filename=\"{name}\""));
    (detail, zip)
}

fn read_entry(zip: &mut Archive, entry: &Value, rebuilt: bool) -> Vec<u8> {
    let path = entry["path"].as_str().unwrap();
    let mut file = zip.by_name(path).unwrap();
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).unwrap();
    assert_eq!(entry["size"], bytes.len());
    assert_eq!(entry["sha256"], hex::encode(Sha256::digest(&bytes)));
    assert_eq!(entry["rebuilt"], rebuilt);
    bytes
}

#[tokio::test]
async fn a_reader_gets_the_exact_captured_originals_and_their_edit_parents() {
    let storage = Rustfs::start().await;
    let case = Library::start(&storage).await;
    let mut plate = ZipWriter::new_append(Cursor::new(fixture())).unwrap();
    plate.set_comment("not recoverable by rebuilding").unwrap();
    let bytes = plate.finish().unwrap().into_inner();
    let parent = uuid(&case.imported["revision_id"]);
    let edit = upload(Uuid::new_v4(), FILE_NAME, &bytes, Some(parent));
    let saved = case.save(edit, 201).await;
    let id = snapshot(&case.api, case.id, case.writer).await;
    let next = Some(uuid(&saved["revision_id"]));
    case.save(upload(Uuid::new_v4(), "later.3mf", &fixture(), next), 201)
        .await;

    let reader = lineage::add_reader(&case).await;
    let before = case.files(reader).await;
    let path = download(case.id, id);
    let (manifest, mut zip) = unpack(case.api.get(&path, Some(reader)).await).await;
    assert_eq!(zip.len(), 3);
    assert_eq!(manifest["id"], json!(id));
    assert_eq!(manifest["project_id"], json!(case.id));
    assert_eq!(manifest["title"], "Desk bracket");
    let plate = &manifest["files"][0];
    assert_eq!(plate["revision_id"], saved["revision_id"]);
    assert_eq!(plate["file_name"], FILE_NAME);
    let path = plate["path"].as_str().unwrap();
    assert_eq!(folder_and_extension(path), ("Plates", "3mf"));
    assert_eq!(read_entry(&mut zip, plate, false), bytes);
    let input = &manifest["dependencies"][0];
    assert_eq!(input["revision_id"], json!(parent));
    let (folder, _) = folder_and_extension(input["path"].as_str().unwrap());
    assert_eq!(folder, "Dependencies");
    assert_eq!(read_entry(&mut zip, input, false), fixture());
    assert_eq!(case.files(reader).await, before);
}

#[tokio::test]
async fn duplicate_and_reserved_names_under_a_hostile_model_stay_distinct_and_portable() {
    let storage = Rustfs::start().await;
    let case = Library::start(&storage).await;
    let model = case.create_model("../Axle\\C:/..", 201).await;
    let mut expected = BTreeMap::new();
    for (name, bytes) in [
        ("CON.step", "one"),
        ("con.STEP", "two"),
        ("LPT¹.step", "three"),
    ] {
        let form = upload(Uuid::new_v4(), name, bytes.as_bytes(), None)
            .text("model_id", uuid(&model["id"]).to_string());
        let saved = case.save(form, 201).await;
        expected.insert(uuid(&saved["revision_id"]), bytes);
    }
    let id = snapshot(&case.api, case.id, case.writer).await;
    let response = case
        .api
        .get(&download(case.id, id), Some(case.writer))
        .await;
    let (manifest, mut zip) = unpack(response).await;
    let mut paths = std::collections::HashSet::new();
    for entry in manifest["files"].as_array().unwrap() {
        if entry["model_id"] != model["id"] {
            continue;
        }
        let path = entry["path"].as_str().unwrap();
        assert!(paths.insert(path.to_lowercase()));
        assert_portable_step_path(path);
        let bytes = expected.remove(&uuid(&entry["revision_id"])).unwrap();
        assert_eq!(read_entry(&mut zip, entry, false), bytes.as_bytes());
    }
    assert!(expected.is_empty());
}

fn assert_portable_step_path(path: &str) {
    let (folder, extension) = folder_and_extension(path);
    assert_eq!(
        (folder, extension.to_lowercase().as_str()),
        ("Models", "step")
    );
    // The first model's folder: separators and the drive colon become underscores,
    // and the trailing dots go.
    assert_eq!(path.split('/').nth(1), Some("M0001 .._Axle_C__"));
    assert!(!path.contains(['\\', ':']));
    assert_eq!(path.split('/').count(), 3);
    for part in path.split('/') {
        assert!(!part.is_empty() && !part.ends_with(['.', ' ']));
        let stem = part.split('.').next().unwrap().to_uppercase();
        assert!(!matches!(stem.as_str(), "CON" | "LPT¹"));
    }
}

#[tokio::test]
async fn only_project_members_can_download_even_with_a_known_snapshot_id() {
    let storage = Rustfs::start().await;
    let case = Library::start(&storage).await;
    let id = snapshot(&case.api, case.id, case.writer).await;
    let path = download(case.id, id);
    response_json(case.api.get(&path, None).await, 401).await;
    response_json(case.api.get(&path, Some(Uuid::new_v4())).await, 404).await;
    let other = form(Uuid::new_v4(), "Other", SOURCE, fixture());
    let other = response_json(case.api.import(case.writer, other).await, 201).await;
    let wrong = download(project_id(&other), id);
    response_json(case.api.get(&wrong, Some(case.writer)).await, 404).await;
}

#[tokio::test]
async fn damaged_or_missing_dependency_rejects_the_entire_zip_even_if_parts_exist() {
    let storage = Rustfs::start().await;
    let case = Library::start(&storage).await;
    let parent = uuid(&case.imported["revision_id"]);
    let mut zip = ZipWriter::new_append(Cursor::new(fixture())).unwrap();
    zip.set_comment("different original").unwrap();
    let bytes = zip.finish().unwrap().into_inner();
    let edit = upload(Uuid::new_v4(), FILE_NAME, &bytes, Some(parent));
    case.save(edit, 201).await;
    let id = snapshot(&case.api, case.id, case.writer).await;
    let path = download(case.id, id);
    let key = blob_key(&fixture());
    let mut gzip = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    gzip.write_all(&vec![0; fixture().len()]).unwrap();
    overwrite_blob(&storage, &key, ByteStream::from(gzip.finish().unwrap())).await;
    response_json(case.api.get(&path, Some(case.writer)).await, 503).await;
    storage
        .s3
        .delete_object()
        .bucket(&storage.bucket)
        .key(key)
        .send()
        .await
        .unwrap();
    response_json(case.api.get(&path, Some(case.writer)).await, 503).await;
}

#[tokio::test]
async fn legacy_packages_report_rebuilt_bytes_and_require_a_verified_manifest() {
    let storage = Rustfs::start().await;
    let case = Library::start(&storage).await;
    owner_sql!(
        case.api.pool(),
        sqlx::query("update project_file_revisions set original=null"),
        execute
    )
    .unwrap();
    let id = snapshot(&case.api, case.id, case.writer).await;
    let path = download(case.id, id);
    let (manifest, mut zip) = unpack(case.api.get(&path, Some(case.writer)).await).await;
    let bytes = read_entry(&mut zip, &manifest["files"][0], true);
    let mut package = ZipArchive::new(Cursor::new(bytes)).unwrap();
    assert_eq!(package.len(), PARTS.len());
    for &(path, expected) in PARTS {
        let mut part = String::new();
        package
            .by_name(path)
            .unwrap()
            .read_to_string(&mut part)
            .unwrap();
        assert_eq!(part, expected);
    }
    owner_sql!(
        case.api.pool(),
        sqlx::query("update project_file_revisions set manifest_sha256=$1").bind(&[0_u8; 32][..]),
        execute,
    )
    .unwrap();
    response_json(case.api.get(&path, Some(case.writer)).await, 503).await;
}

#[tokio::test]
async fn a_move_during_export_rejects_the_spool_and_retry_uses_the_new_location() {
    let storage = Rustfs::start().await;
    let (relay, task, reading, resume) =
        settings::gated_rustfs_relay(storage.server.endpoint.clone(), Method::GET).await;
    let case = moves::LibraryMove::start(&storage, &relay).await;
    let project = project_id(&case.project);
    let id = snapshot(&case.api, project, case.writer).await;
    let path = download(project, id);
    let (stale, ()) = tokio::join!(case.api.get(&path, Some(case.writer)), async {
        tokio::time::timeout(Duration::from_secs(10), reading.notified())
            .await
            .unwrap();
        case.move_to(case.writer, &case.project, &case.archive, 200)
            .await;
        resume.notify_one();
    });
    response_json(stale, 409).await;
    task.abort();
    let (manifest, mut zip) = unpack(case.api.get(&path, Some(case.writer)).await).await;
    assert_eq!(
        read_entry(&mut zip, &manifest["files"][0], false),
        fixture()
    );
}
