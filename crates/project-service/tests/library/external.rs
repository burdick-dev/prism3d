use super::moves::LibraryMove;
use super::revisions::{Library, file, upload, uuid};
use super::working::{disk_manifest, manifest, object, ready_directory, status};
use super::*;
use reqwest::Method;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use tokio::fs;

const SCAN: &str = "external-changes/scan";
const APPLY: &str = "external-changes/apply";

#[path = "external/moves.rs"]
mod binding;
#[path = "external/policies.rs"]
mod policies;

impl Library {
    async fn on_disk(storage: &Rustfs) -> (Self, tempfile::TempDir, PathBuf) {
        let setup = LibraryMove::start(storage, &storage.server.endpoint).await;
        let moved = setup
            .move_to(setup.writer, &setup.project, &setup.archive, 200)
            .await;
        let case = Self {
            id: project_id(&moved),
            api: setup.api,
            writer: setup.writer,
            imported: moved,
        };
        let info = status(&case.api, case.id, case.writer).await;
        let directory = setup
            .root
            .path()
            .join(ready_directory(&info, &setup.archive));
        (case, setup.root, directory)
    }

    async fn external(&self, profile: Uuid, route: &str, body: &Value) -> Response {
        self.json_request(profile, Method::POST, route, body.clone())
            .send()
            .await
            .unwrap()
    }

    // Even unchanged, freshly published copies may be pending for two seconds.
    async fn settled_scan(&self) -> Value {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
        loop {
            let response = self.external(self.writer, SCAN, &json!({})).await;
            let scan = response_json(response, 200).await;
            let changes = scan["changes"].as_array().unwrap();
            if !changes.iter().any(|change| change["kind"] == "pending") {
                assert!(scan["generation"].is_number());
                assert_eq!(
                    scan["location_revision"],
                    self.imported["location_revision"]
                );
                return scan;
            }
            assert!(tokio::time::Instant::now() < deadline, "{scan}");
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
    }

    async fn apply(&self, approval: &Value) -> Value {
        response_json(self.external(self.writer, APPLY, approval).await, 200).await
    }

    async fn reject(&self, approval: &Value) {
        let response = self.external(self.writer, APPLY, approval).await;
        let status = response.status().as_u16();
        assert!(matches!(status, 409 | 422), "{status}: {approval}");
        response_json(response, status).await;
    }
}

fn approval(scan: &Value, kind: &str, path: &str) -> Value {
    let change = scan["changes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["path"] == path)
        .unwrap_or_else(|| panic!("missing {path} in {scan}"));
    assert_eq!(change["kind"], kind, "{scan}");
    json!({
        "generation": scan["generation"],
        "location_revision": scan["location_revision"],
        "change": change,
    })
}

async fn write_settled(path: &Path, bytes: &[u8]) {
    fs::write(path, bytes).await.unwrap();
    fs::File::open(path)
        .await
        .unwrap()
        .set_modified(SystemTime::now() - Duration::from_secs(60))
        .await
        .unwrap();
}

async fn assert_external_revision(
    case: &Library,
    revision: &Value,
    receipt: &Value,
    parent: &Value,
    bytes: &[u8],
) {
    assert_eq!(revision["id"], receipt["revision_id"]);
    assert_eq!(revision.get("parent_revision_id"), Some(parent));
    assert_eq!(revision["origin"], "external");
    assert_eq!(revision.get("saved_by"), Some(&Value::Null));
    assert_eq!(revision["sha256"], hex::encode(Sha256::digest(bytes)));
    let path = format!("/{}/revisions/{}/original", case.id, uuid(&revision["id"]));
    let download = case.api.get(&path, Some(case.writer)).await;
    assert_eq!(download.status(), 200);
    assert_eq!(download.bytes().await.unwrap(), bytes);
}

#[tokio::test]
async fn only_a_writer_can_review_and_import_a_rustfs_file_then_edit_it_in_place() {
    let storage = Rustfs::start().await;
    let case = Library::start(&storage).await;
    let info = status(&case.api, case.id, case.writer).await;
    let directory = ready_directory(&info, &case.imported["location_id"]);
    let before = manifest(&storage, directory).await;
    let initial = case.files(case.writer).await;
    let model = &initial["models"][0]["id"];
    let path = "Models/bracket.step";
    let key = format!("{directory}/{path}");
    overwrite_blob(&storage, &key, ByteStream::from_static(b"draft")).await;

    let scan = case.settled_scan().await;
    assert_eq!(scan["generation"], before["generation"]);
    assert_eq!(
        scan["changes"],
        json!([{
            "kind":"new", "path":path, "previous_path":null, "model_id":null,
            "file_id":null, "revision_id":null, "revision_number":null,
            "size":5, "sha256":hex::encode(Sha256::digest(b"draft"))
        }])
    );
    let mut add = approval(&scan, "new", path);
    add["model_id"] = model.clone();
    for profile in [lineage::add_reader(&case).await, Uuid::new_v4()] {
        response_json(case.external(profile, SCAN, &json!({})).await, 404).await;
        response_json(case.external(profile, APPLY, &add).await, 404).await;
    }
    assert_eq!(case.files(case.writer).await, initial);
    assert_eq!(manifest(&storage, directory).await, before);
    assert_eq!(object(&storage, directory, path).await, b"draft");

    let first = case.apply(&add).await;
    let id = &first["file_id"];
    let added = manifest(&storage, directory).await;
    assert_eq!(file(&added, id)["path"], path);
    assert_eq!(file(&added, id)["model_id"], *model);
    assert_eq!(case.settled_scan().await["changes"], json!([]));

    overwrite_blob(&storage, &key, ByteStream::from_static(b"final")).await;
    let scan = case.settled_scan().await;
    assert_eq!(
        scan["changes"],
        json!([{
            "kind":"modified", "path":path, "previous_path":null, "model_id":model,
            "file_id":id, "revision_id":first["revision_id"], "revision_number":1,
            "size":5, "sha256":hex::encode(Sha256::digest(b"final"))
        }])
    );
    let edit = approval(&scan, "modified", path);
    let second = case.apply(&edit).await;
    assert_eq!(second["file_id"], *id);
    case.reject(&edit).await;
    assert_eq!(case.settled_scan().await["changes"], json!([]));
    let published = manifest(&storage, directory).await;
    assert_eq!(file(&published, id)["path"], path);
    assert_eq!(file(&published, id)["revision_id"], second["revision_id"]);
    assert_eq!(object(&storage, directory, path).await, b"final");
    let listing = case.files(case.writer).await;
    assert_eq!(listing["files"].as_array().unwrap().len(), 2);
    let cad = file(&listing, id);
    assert_eq!(cad["model_id"], *model);
    let history = cad["revisions"].as_array().unwrap();
    assert_eq!(history.len(), 2);
    assert_external_revision(&case, &history[0], &first, &Value::Null, b"draft").await;
    assert_external_revision(&case, &history[1], &second, &first["revision_id"], b"final").await;
}

#[tokio::test]
async fn the_writer_can_review_an_external_capture_without_reuploading() {
    let storage = Rustfs::start().await;
    let (case, _root, directory) = Library::on_disk(&storage).await;
    let path = "Models/authorized.step";
    fs::create_dir_all(directory.join("Models")).await.unwrap();
    write_settled(&directory.join(path), b"original").await;
    let scan = case.settled_scan().await;
    let entry = case.apply(&approval(&scan, "new", path)).await;
    let id = uuid(&entry["revision_id"]);
    let grant = json!({"basis":"own_design","uses":{
        "managed_storage":"allowed","editable_copy":"allowed","remix":"allowed"
    }});
    let result = rights::declare(&case, id, &grant).await;
    assert_eq!(result.status(), 204);
    let history = case.files(case.writer).await;
    let save = &file(&history, &entry["file_id"])["revisions"][0];
    assert_eq!(save["attribution"]["method"], "working_directory");
    assert_eq!(save["permissions"]["uses"]["remix"], "allowed");
    assert_eq!(save["permissions"]["in_scope"], true);
    case.save(
        upload(Uuid::new_v4(), "authorized.step", b"edit", Some(id)),
        201,
    )
    .await;
}

#[tokio::test]
async fn an_old_copy_cannot_store_a_restricted_branch_before_authorization() {
    let storage = Rustfs::start().await;
    let api = Api::start(storage.config()).await;
    let writer = Uuid::new_v4();
    let mut group = rights::selection(local::location(&api, writer).await);
    group["entries"][1]["permission"]["uses"]["remix"] = json!("restricted");
    let saved = rights::submit(&api, writer, &group, 201).await;
    let case = rights::open(api, writer, &saved).await;
    let parent = uuid(&saved["entries"][0]["revision_id"]);
    let old = "Models/Model 1/part.step";
    let current = upload(Uuid::new_v4(), "part.step", b"new", Some(parent));
    let latest = case.save(current, 201).await;
    let grant = &group["entries"][0]["permission"];
    let review = rights::declare(&case, uuid(&latest["revision_id"]), grant).await;
    assert_eq!(review.status(), 204);
    let path = format!("revisions/{parent}/inputs");
    let input = &saved["entries"][1]["revision_id"];
    case.put(&path, json!({"revision_ids":[input]}), 200).await;
    let info = status(&case.api, case.id, writer).await;
    let key = format!("{}/{old}", info["directory"].as_str().unwrap());
    overwrite_blob(
        &storage,
        &key,
        ByteStream::from_static(b"restricted branch"),
    )
    .await;
    let scan = case.settled_scan().await;
    let request = approval(&scan, "conflict", old);
    response_json(case.external(writer, APPLY, &request).await, 403).await;
    let digest = hex::encode(Sha256::digest(b"restricted branch"));
    let list = storage
        .s3
        .list_objects_v2()
        .bucket(&storage.bucket)
        .prefix(format!("parts/sha256/{digest}"))
        .send()
        .await
        .unwrap();
    assert!(
        list.contents().is_empty(),
        "an unauthorized branch reached storage"
    );
}

#[tokio::test]
async fn only_an_edited_old_copy_conflicts_and_branches_from_its_own_revision() {
    let storage = Rustfs::start().await;
    let (case, _root, directory) = Library::on_disk(&storage).await;
    let save = |bytes: &'static [u8], parent| upload(Uuid::new_v4(), "mount.step", bytes, parent);
    let first = case.save(save(b"base", None), 201).await;
    let parent = uuid(&first["revision_id"]);
    let latest = case.save(save(b"newer", Some(parent)), 201).await;
    let id = &first["file_id"];
    let published = disk_manifest(&directory).await;
    let newer = directory.join(file(&published, id)["path"].as_str().unwrap());
    let before = case.files(case.writer).await;
    assert_eq!(case.settled_scan().await["changes"], json!([]));

    let old = "Models/mount.step";
    write_settled(&directory.join(old), b"branch").await;
    let scan = case.settled_scan().await;
    let branch = approval(&scan, "conflict", old);
    assert_eq!(branch["change"]["file_id"], *id);
    assert_eq!(branch["change"]["revision_id"], first["revision_id"]);
    assert_eq!(branch["change"]["revision_number"], 1);
    let mut forged = branch.clone();
    forged["change"]["kind"] = json!("modified");
    forged["change"]["revision_id"] = latest["revision_id"].clone();
    forged["change"]["revision_number"] = json!(2);
    case.reject(&forged).await;
    assert_eq!(case.files(case.writer).await, before);

    let saved = case.apply(&branch).await;
    assert_eq!(saved["file_id"], *id);
    let listing = case.files(case.writer).await;
    let revisions = file(&listing, id)["revisions"].as_array().unwrap();
    assert_eq!(revisions.len(), 3);
    assert_eq!(
        &revisions[..2],
        file(&before, id)["revisions"].as_array().unwrap()
    );
    assert_external_revision(
        &case,
        &revisions[2],
        &saved,
        &first["revision_id"],
        b"branch",
    )
    .await;
    assert_eq!(fs::read(newer).await.unwrap(), b"newer");
    assert_eq!(fs::read(directory.join(old)).await.unwrap(), b"branch");
    assert_eq!(case.settled_scan().await["changes"], json!([]));
}

#[tokio::test]
async fn a_move_needs_one_matching_extension_and_hash_and_restore_never_replaces_a_file() {
    let storage = Rustfs::start().await;
    let (case, _root, directory) = Library::on_disk(&storage).await;
    let cad = upload(Uuid::new_v4(), "mount.step", b"geometry", None);
    let saved = case.save(cad, 201).await;
    let initial = case.files(case.writer).await;
    let before = disk_manifest(&directory).await;
    let old = "Models/mount.step";
    let new = "Models/Hardware/pivot.step";
    let moved = directory.join(new);
    fs::create_dir(directory.join("Models/Hardware"))
        .await
        .unwrap();
    fs::rename(directory.join(old), &moved).await.unwrap();
    let other = "Models/second.step";
    write_settled(&directory.join(other), b"geometry").await;

    let ambiguous = case.settled_scan().await;
    assert_eq!(ambiguous["changes"].as_array().unwrap().len(), 3);
    approval(&ambiguous, "missing", old);
    approval(&ambiguous, "new", new);
    approval(&ambiguous, "new", other);
    let mesh = "Models/second.stl";
    fs::rename(directory.join(other), directory.join(mesh))
        .await
        .unwrap();
    let scan = case.settled_scan().await;
    assert_eq!(scan["changes"].as_array().unwrap().len(), 2);
    approval(&scan, "new", mesh);
    let rename = approval(&scan, "renamed", new);
    assert_eq!(rename["change"]["previous_path"], old);
    assert_eq!(rename["change"]["file_id"], saved["file_id"]);
    assert_eq!(rename["change"]["revision_id"], saved["revision_id"]);
    assert_eq!(disk_manifest(&directory).await, before);
    assert!(!fs::try_exists(directory.join(old)).await.unwrap());
    assert_eq!(case.apply(&rename).await, saved);
    let published = disk_manifest(&directory).await;
    assert_eq!(file(&published, &saved["file_id"])["path"], new);
    assert!(!fs::try_exists(directory.join(old)).await.unwrap());

    fs::remove_file(&moved).await.unwrap();
    let missing = case.settled_scan().await;
    let restore = approval(&missing, "missing", new);
    assert_eq!(restore["change"]["size"], 8);
    assert_eq!(
        restore["change"]["sha256"],
        hex::encode(Sha256::digest(b"geometry"))
    );
    assert!(!fs::try_exists(&moved).await.unwrap());
    write_settled(&moved, b"work since scan").await;
    case.reject(&restore).await;
    assert_eq!(fs::read(&moved).await.unwrap(), b"work since scan");
    fs::remove_file(&moved).await.unwrap();
    let restore = approval(&case.settled_scan().await, "missing", new);
    assert_eq!(case.apply(&restore).await, saved);
    assert_eq!(fs::read(&moved).await.unwrap(), b"geometry");
    assert_eq!(fs::read(directory.join(mesh)).await.unwrap(), b"geometry");
    let restored = case.files(case.writer).await;
    assert_eq!(restored["files"], initial["files"]);
    assert_eq!(restored["models"], initial["models"]);
    assert_eq!(restored["generation"], published["generation"]);
    let remaining = case.settled_scan().await;
    assert_eq!(remaining["changes"].as_array().unwrap().len(), 1);
    approval(&remaining, "new", mesh);
}

#[tokio::test]
async fn confirming_a_second_move_and_moving_back_keep_the_same_revision() {
    let storage = Rustfs::start().await;
    let (case, _root, directory) = Library::on_disk(&storage).await;
    let saved = case
        .save(upload(Uuid::new_v4(), "clip.obj", b"geometry", None), 201)
        .await;
    let original = "Models/clip.obj";
    write_settled(&directory.join(original), b"geometry").await;
    let confirm = async |previous: &str, path: &str| {
        fs::rename(directory.join(previous), directory.join(path))
            .await
            .unwrap();
        let change = approval(&case.settled_scan().await, "renamed", path);
        assert_eq!(change["change"]["previous_path"], previous);
        assert_eq!(case.apply(&change).await, saved);
    };
    confirm(original, "Models/first.obj").await;
    confirm("Models/first.obj", "Models/second.obj").await;
    confirm("Models/second.obj", original).await;
    let listing = case.files(case.writer).await;
    assert_eq!(
        file(&listing, &saved["file_id"])["revisions"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

#[tokio::test]
async fn confirmation_is_bound_to_the_reviewed_bytes_generation_location_and_writer() {
    let storage = Rustfs::start().await;
    let (case, _root, directory) = Library::on_disk(&storage).await;
    let path = "Plates/notes.txt";
    let notes = directory.join(path);
    write_settled(&notes, b"first").await;
    let add = approval(&case.settled_scan().await, "new", path);
    let mut forged = add.clone();
    forged["location_revision"] = json!(Uuid::new_v4());
    case.reject(&forged).await;
    let mut forged = add.clone();
    forged["change"]["path"] = json!("../other.txt");
    case.reject(&forged).await;

    // A different edit advanced the generation, not the bytes being reviewed.
    case.create_model("Axle", 201).await;
    case.reject(&add).await;
    let before = case.files(case.writer).await;
    let fresh = approval(&case.settled_scan().await, "new", path);
    assert_ne!(add["generation"], fresh["generation"]);
    write_settled(&notes, b"later").await;
    case.reject(&fresh).await;
    let current = approval(&case.settled_scan().await, "new", path);
    sqlx::query("update project_members set access='read' where project_id=$1 and profile_id=$2")
        .bind(case.id)
        .bind(case.writer)
        .execute(case.api.pool())
        .await
        .unwrap();
    response_json(case.external(case.writer, APPLY, &current).await, 404).await;
    assert_eq!(case.files(case.writer).await, before);
    assert_eq!(fs::read(notes).await.unwrap(), b"later");
}

#[tokio::test]
async fn a_pending_plate_can_only_be_imported_once_after_it_settles() {
    let storage = Rustfs::start().await;
    let (case, _root, directory) = Library::on_disk(&storage).await;
    let before = case.files(case.writer).await;
    let path = format!("Plates/{FILE_NAME}");
    let plate = directory.join(&path);
    write_settled(&plate, b"invalid zip").await;
    let edit = approval(&case.settled_scan().await, "modified", &path);
    response_json(case.external(case.writer, APPLY, &edit).await, 422).await;

    let mut zip = ZipWriter::new_append(Cursor::new(fixture())).unwrap();
    zip.set_comment("edited in a slicer").unwrap();
    let bytes = zip.finish().unwrap().into_inner();
    fs::write(&plate, &bytes).await.unwrap();
    fs::File::open(&plate)
        .await
        .unwrap()
        .set_modified(SystemTime::now() + Duration::from_secs(60))
        .await
        .unwrap();
    let pending = response_json(case.external(case.writer, SCAN, &json!({})).await, 200).await;
    case.reject(&approval(&pending, "pending", &path)).await;
    assert_eq!(case.files(case.writer).await, before);

    write_settled(&plate, &bytes).await;
    let edit = approval(&case.settled_scan().await, "modified", &path);
    let submit = || case.external(case.writer, APPLY, &edit);
    let (a, b) = tokio::join!(submit(), submit());
    let (saved, stale) = if a.status() == 200 { (a, b) } else { (b, a) };
    let saved = response_json(saved, 200).await;
    assert!(matches!(stale.status().as_u16(), 409 | 422));
    assert_eq!(saved["file_id"], before["files"][0]["id"]);
    let listing = case.files(case.writer).await;
    let revisions = file(&listing, &saved["file_id"])["revisions"]
        .as_array()
        .unwrap();
    assert_eq!(revisions.len(), 2);
    assert_eq!(revisions[0], before["files"][0]["revisions"][0]);
    assert_external_revision(
        &case,
        &revisions[1],
        &saved,
        &case.imported["revision_id"],
        &bytes,
    )
    .await;
    originals::assert_bytes(&case.api, case.writer, &case.imported, &fixture()).await;
}

#[tokio::test]
async fn review_requires_an_available_directory_and_the_published_manifest() {
    let storage = Rustfs::start().await;
    let (case, _root, directory) = Library::on_disk(&storage).await;
    let before = case.files(case.writer).await;
    let path = "Plates/another.3mf";
    write_settled(&directory.join(path), &fixture()).await;
    let add = approval(&case.settled_scan().await, "new", path);
    let offline = Library {
        api: Api::start_on(case.api.postgres.clone(), storage.config()).await,
        id: case.id,
        writer: case.writer,
        imported: case.imported.clone(),
    };
    for (route, body) in [(SCAN, json!({})), (APPLY, add.clone())] {
        response_json(offline.external(case.writer, route, &body).await, 503).await;
    }

    let document = directory.join("project.json");
    let mut forged = disk_manifest(&directory).await;
    forged["files"][0]["path"] = json!(path);
    fs::write(&document, forged.to_string()).await.unwrap();
    for (route, body) in [(SCAN, json!({})), (APPLY, add.clone())] {
        response_json(case.external(case.writer, route, &body).await, 409).await;
    }
    assert_eq!(disk_manifest(&directory).await, forged);
    fs::remove_file(&document).await.unwrap();
    response_json(case.external(case.writer, SCAN, &json!({})).await, 409).await;
    response_json(case.external(case.writer, APPLY, &add).await, 409).await;
    assert!(!fs::try_exists(document).await.unwrap());
    assert_eq!(case.files(case.writer).await, before);
}

#[tokio::test]
async fn an_older_publication_cannot_be_scanned_while_a_new_save_is_blocked() {
    let storage = Rustfs::start().await;
    let case = Library::start(&storage).await;
    let info = status(&case.api, case.id, case.writer).await;
    let directory = ready_directory(&info, &case.imported["location_id"]);
    let path = "Documents/notes.txt";
    let key = format!("{directory}/{path}");
    overwrite_blob(&storage, &key, ByteStream::from_static(b"external")).await;
    let save = upload(Uuid::new_v4(), "notes.txt", b"different", None);
    let saved = case.save(save, 201).await;
    let pending = status(&case.api, case.id, case.writer).await;
    assert_eq!(pending["published"], true);
    assert_eq!(pending["ready"], false);
    response_json(case.external(case.writer, SCAN, &json!({})).await, 409).await;
    assert_eq!(object(&storage, directory, path).await, b"external");

    // A later save publishes at a new path. The occupied first path was
    // reserved but never copied, so its contents have no known parent.
    let edit = upload(
        Uuid::new_v4(),
        "notes.txt",
        b"next",
        Some(uuid(&saved["revision_id"])),
    );
    case.save(edit, 201).await;
    let add = approval(&case.settled_scan().await, "new", path);
    let adopted = case.apply(&add).await;
    assert_ne!(adopted["file_id"], saved["file_id"]);
    assert_eq!(case.settled_scan().await["changes"], json!([]));
}
