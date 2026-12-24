use super::moves::LibraryMove;
use super::revisions::{Library, file, upload, uuid};
use super::*;
use sha2::{Digest, Sha256};
use tokio::fs;

pub(super) async fn status(api: &Api, id: Uuid, profile: Uuid) -> Value {
    let path = format!("/{id}/working-directory");
    response_json(api.get(&path, Some(profile)).await, 200).await
}

pub(super) fn ready_directory<'a>(status: &'a Value, location: &Value) -> &'a str {
    assert_eq!(status["location_id"], *location);
    assert_eq!(status["ready"], true, "{status}");
    assert_eq!(status["published"], true, "{status}");
    let directory = status["directory"].as_str().unwrap();
    let (root, name) = directory.split_once('/').unwrap();
    let (title, _tag) = name.rsplit_once(" [").unwrap();
    assert_eq!(root, "Projects", "{directory}");
    // A restored copy is filed under its own title.
    assert!(
        ["Desk bracket", "Desk bracket copy"].contains(&title),
        "{directory}"
    );
    assert_eq!(directory.split('/').count(), 2);
    directory
}

async fn attachment(api: &Api, id: Uuid, profile: Uuid) -> Value {
    let path = format!("/{id}/project.json");
    let response = api.get(&path, Some(profile)).await;
    assert_eq!(response.status(), 200, "download working manifest");
    // Browsers save the download under this name.
    assert_eq!(
        response.headers()["content-disposition"],
        "attachment; filename=\"project.json\""
    );
    response_json(response, 200).await
}

pub(super) async fn object(storage: &Rustfs, directory: &str, path: &str) -> Vec<u8> {
    storage
        .s3
        .get_object()
        .bucket(&storage.bucket)
        .key(format!("{directory}/{path}"))
        .send()
        .await
        .unwrap()
        .body
        .collect()
        .await
        .unwrap()
        .into_bytes()
        .to_vec()
}

pub(super) async fn manifest(storage: &Rustfs, directory: &str) -> Value {
    serde_json::from_slice(&object(storage, directory, "project.json").await).unwrap()
}

pub(super) async fn disk_manifest(directory: &std::path::Path) -> Value {
    serde_json::from_slice(&fs::read(directory.join("project.json")).await.unwrap()).unwrap()
}

#[tokio::test]
async fn import_publishes_the_exact_archive_and_a_portable_manifest_in_rustfs() {
    let storage = Rustfs::start().await;
    let case = Library::start(&storage).await;
    let info = status(&case.api, case.id, case.writer).await;
    let directory = ready_directory(&info, &case.imported["location_id"]);
    let published = manifest(&storage, directory).await;
    assert_eq!(published["schema_version"], 1);
    assert_eq!(published["project_id"], case.imported["id"]);
    assert_eq!(published["title"], "Desk bracket");
    assert!(!published["generation"].is_null());
    assert_eq!(published["files"].as_array().unwrap().len(), 1);

    let history = case.files(case.writer).await;
    let imported = &history["files"][0];
    let model = &published["models"][0];
    assert_eq!(model["id"], imported["model_id"]);
    assert_eq!(model["name"], "Model 1");
    let plate = file(&published, &imported["id"]);
    assert_eq!(
        plate["attribution"],
        imported["revisions"][0]["attribution"]
    );
    assert!(published.get("attribution_source").is_none());
    assert_eq!(plate["model_id"], model["id"]);
    assert_eq!(plate["revision_id"], case.imported["revision_id"]);
    assert_eq!(plate["kind"], "print");
    assert_eq!(plate["file_name"], FILE_NAME);
    assert_eq!(plate.get("parent_revision_id"), Some(&Value::Null));
    assert_eq!(plate.get("derivation"), Some(&Value::Null));
    let bytes = fixture();
    assert_eq!(plate["size"], bytes.len());
    assert_eq!(plate["sha256"], hex::encode(Sha256::digest(&bytes)));
    let path = format!("Plates/{FILE_NAME}");
    assert_eq!(plate["path"], path);
    let reader = lineage::add_reader(&case).await;
    let view = status(&case.api, case.id, reader).await;
    assert_eq!(
        view["location_revision"],
        case.imported["location_revision"]
    );
    assert_eq!(
        view["files"],
        json!([{
            "id": imported["id"], "revision_id": plate["revision_id"], "path": path
        }])
    );
    assert_eq!(object(&storage, directory, &path).await, bytes);
    assert_eq!(attachment(&case.api, case.id, case.writer).await, published);

    let key = format!("{directory}/{path}");
    overwrite_blob(&storage, &key, ByteStream::from_static(b"external edit")).await;
    originals::assert_bytes(&case.api, case.writer, &case.imported, &bytes).await;
    assert_eq!(object(&storage, directory, &path).await, b"external edit");
}

// Seed a pending save from before Projects kept the original archive. The
// previous publication and its path receipt still refer to the earlier save.
async fn pending_legacy_package(case: &Library) -> Uuid {
    let revision = Uuid::new_v4();
    let prior = uuid(&case.imported["revision_id"]);
    owner_sql!(case.api.pool(), |pool| {
        let mut tx = pool.begin().await.unwrap();
        sqlx::query(
            "insert into project_file_revisions
                (id, file_id, saved_by, origin, source_url, manifest, manifest_sha256, revision_number)
            select $1, file_id, saved_by, origin, source_url, manifest, $3, revision_number + 1
            from project_file_revisions where id=$2",
        ).bind(revision).bind(prior).bind(&[0_u8; 32][..])
        .execute(&mut *tx)
        .await.unwrap();
        sqlx::query(
            "insert into project_revision_credits (revision_id, attribution)
             select $1, attribution from project_revision_credits where revision_id=$2",
        )
        .bind(revision)
        .bind(prior)
        .execute(&mut *tx)
        .await
        .unwrap();
        sqlx::query("update projects set working_generation=working_generation+1 where id=$1")
            .bind(case.id)
            .execute(&mut *tx)
            .await
            .unwrap();
        tx.commit().await.unwrap();
    });
    revision
}

#[tokio::test]
async fn legacy_package_publication_keeps_the_last_manifest_until_verified_parts_can_be_rebuilt() {
    let storage = Rustfs::start().await;
    let case = Library::start(&storage).await;
    let info = status(&case.api, case.id, case.writer).await;
    let directory = ready_directory(&info, &case.imported["location_id"]);
    let before = manifest(&storage, directory).await;
    let previous = &before["files"][0];
    let old_path = previous["path"].as_str().unwrap();
    let revision = pending_legacy_package(&case).await;

    case.api.prepare_directory(case.id, case.writer, 503).await;
    let pending = status(&case.api, case.id, case.writer).await;
    assert_eq!(pending["ready"], false);
    assert_eq!(pending["published"], true);
    assert_eq!(pending["files"], json!([]));
    assert_eq!(manifest(&storage, directory).await, before);
    assert_eq!(attachment(&case.api, case.id, case.writer).await, before);

    owner_sql!(
        case.api.pool(),
        sqlx::query(
            "update project_file_revisions set manifest_sha256=prior.manifest_sha256
         from project_file_revisions prior where project_file_revisions.id=$1 and prior.id=$2",
        )
        .bind(revision)
        .bind(uuid(&case.imported["revision_id"])),
        execute
    )
    .unwrap();

    let retry = case.api.prepare_directory(case.id, case.writer, 200).await;
    assert_eq!(
        ready_directory(&retry, &case.imported["location_id"]),
        directory
    );
    let published = manifest(&storage, directory).await;
    assert_eq!(published["generation"], pending["generation"]);
    assert_eq!(attachment(&case.api, case.id, case.writer).await, published);
    let entry = file(&published, &previous["id"]);
    assert_eq!(entry["revision_id"], json!(revision));
    assert_eq!(entry["rebuilt"], true);
    let path = entry["path"].as_str().unwrap();
    assert_ne!(path, old_path);
    assert_eq!(object(&storage, directory, old_path).await, fixture());
    let bytes = object(&storage, directory, path).await;
    assert_eq!(entry["size"], bytes.len());
    assert_eq!(entry["sha256"], hex::encode(Sha256::digest(&bytes)));
    let mut package = ZipArchive::new(Cursor::new(bytes)).unwrap();
    assert_eq!(package.len(), PARTS.len());
    for &(name, expected) in PARTS {
        let mut part = String::new();
        package
            .by_name(name)
            .unwrap()
            .read_to_string(&mut part)
            .unwrap();
        assert_eq!(part, expected);
    }
}

// Each 80-character model adds 267 bytes to the pretty schema-v1 document.
// Seed valid names in bulk rather than publishing thousands of generations.
async fn seed_models(case: &Library, count: i32) {
    owner_sql!(case.api.pool(), |pool| {
        let mut tx = pool.begin().await.unwrap();
        for n in 1..=count {
            sqlx::query("insert into project_models (id, project_id, name) values ($1, $2, $3)")
                .bind(Uuid::new_v4())
                .bind(case.id)
                .bind(format!("{n:080}"))
                .execute(&mut *tx)
                .await
                .unwrap();
        }
        tx.commit().await.unwrap();
    });
}

#[tokio::test]
async fn working_credit_falls_back_to_revision_ids_when_inline_credit_would_not_fit() {
    let storage = Rustfs::start().await;
    let case = Library::start(&storage).await;
    // Leave less room than even the fallback marker in the pretty base manifest.
    case.create_model(&"A".repeat(35), 201).await;
    seed_models(&case, 15_703).await;
    let saved = case
        .save(upload(Uuid::new_v4(), "notes.txt", b"one", None), 201)
        .await;
    let info = status(&case.api, case.id, case.writer).await;
    let directory = ready_directory(&info, &case.imported["location_id"]);
    let bytes = object(&storage, directory, "project.json").await;
    assert!(bytes.len() <= 4 * 1024 * 1024);
    let published: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(published["attribution_source"], "revision_id");
    assert_eq!(published["models"].as_array().unwrap().len(), 15_705);
    assert_eq!(published["generation"], info["generation"]);
    assert_eq!(published["files"].as_array().unwrap().len(), 2);
    let history = case.files(case.writer).await;
    for entry in published["files"].as_array().unwrap() {
        let revision = &file(&history, &entry["id"])["revisions"][0];
        assert_eq!(entry["revision_id"], revision["id"]);
        assert!(entry.get("attribution").is_none());
        assert!(revision["attribution"]["method"].is_string());
    }
    let notes = file(&published, &saved["file_id"]);
    assert_eq!(notes["sha256"], hex::encode(Sha256::digest(b"one")));
    assert_eq!(
        object(&storage, directory, "Documents/notes.txt").await,
        b"one"
    );
    assert_eq!(attachment(&case.api, case.id, case.writer).await, published);
}

#[tokio::test]
async fn optional_license_url_cannot_displace_a_valid_working_baseline() {
    let storage = Rustfs::start().await;
    let api = Api::start(storage.config()).await;
    let writer = Uuid::new_v4();
    let mut plan = credit::selection(local::location(&api, writer).await);
    let terms = format!("https://example.org/{}", "a".repeat(4000));
    plan["entries"][0]["attribution"] = json!({"license_url": terms});
    let receipt = credit::submit(&api, writer, &plan, 201).await;
    let case = credit::open(api, writer, &receipt).await;
    seed_models(&case, 15_700).await;
    case.create_model("Housing", 201).await;

    let info = status(&case.api, case.id, writer).await;
    assert_eq!(info["ready"], true);
    let mut published = attachment(&case.api, case.id, writer).await;
    assert_eq!(published["attribution_source"], "revision_id");
    assert_eq!(published.get("license"), Some(&Value::Null));
    // The pretty schema-v1 baseline fits, but adding the URL would exceed 4 MiB.
    published
        .as_object_mut()
        .unwrap()
        .remove("attribution_source");
    let limit = 4 * 1024 * 1024;
    assert!(serde_json::to_vec_pretty(&published).unwrap().len() <= limit);
    published["license"] = json!(terms);
    assert!(serde_json::to_vec_pretty(&published).unwrap().len() > limit);
}

#[tokio::test]
async fn an_oversized_base_manifest_leaves_the_last_publication_intact() {
    let storage = Rustfs::start().await;
    let case = Library::start(&storage).await;
    let info = status(&case.api, case.id, case.writer).await;
    let directory = ready_directory(&info, &case.imported["location_id"]);
    let before = manifest(&storage, directory).await;
    seed_models(&case, 15_705).await;
    case.save(upload(Uuid::new_v4(), "notes.txt", b"one", None), 201)
        .await;
    assert_eq!(
        status(&case.api, case.id, case.writer).await["ready"],
        false
    );
    case.api.prepare_directory(case.id, case.writer, 422).await;
    assert_eq!(manifest(&storage, directory).await, before);
    assert_eq!(attachment(&case.api, case.id, case.writer).await, before);
}

#[tokio::test]
async fn assigning_and_renaming_a_model_publishes_new_paths_without_removing_old_ones() {
    let storage = Rustfs::start().await;
    let case = Library::start(&storage).await;
    let info = status(&case.api, case.id, case.writer).await;
    let directory = ready_directory(&info, &case.imported["location_id"]);
    let cad = upload(Uuid::new_v4(), "hinge.step", b"geometry", None);
    let saved = case.save(cad, 201).await;
    let id = &saved["file_id"];
    let initial = manifest(&storage, directory).await;
    let loose = file(&initial, id);
    assert_eq!(loose.get("model_id"), Some(&Value::Null));
    assert_eq!(loose["path"], "Models/hinge.step");

    let model = case.create_model("Hinge", 201).await;
    let model_id = uuid(&model["id"]);
    let created = manifest(&storage, directory).await;
    let has_model = |doc: &Value, name: &str| {
        doc["models"]
            .as_array()
            .unwrap()
            .iter()
            .any(|entry| entry["id"] == model["id"] && entry["name"] == name)
    };
    assert!(has_model(&created, "Hinge"));
    let assignment = format!("files/{}/model", uuid(id));
    case.put(&assignment, json!({"model_id": model_id}), 200)
        .await;
    let grouped = manifest(&storage, directory).await;
    assert_eq!(file(&grouped, id)["model_id"], model["id"]);
    assert_eq!(file(&grouped, id)["path"], "Models/Hinge/hinge.step");

    let rename = format!("models/{model_id}");
    case.put(&rename, json!({"name": "Pivot"}), 200).await;
    let renamed = manifest(&storage, directory).await;
    assert!(has_model(&renamed, "Pivot"));
    assert_ne!(renamed["generation"], grouped["generation"]);
    let current = file(&renamed, id);
    assert_eq!(current["path"], "Models/Pivot/hinge.step");
    assert_eq!(current["revision_id"], saved["revision_id"]);
    let paths = status(&case.api, case.id, case.writer).await;
    assert_eq!(file(&paths, id)["path"], current["path"]);
    let history = case.files(case.writer).await;
    assert_eq!(history["generation"], renamed["generation"]);
    assert_eq!(paths["generation"], history["generation"]);
    for path in [
        "Models/hinge.step",
        "Models/Hinge/hinge.step",
        "Models/Pivot/hinge.step",
    ] {
        assert_eq!(object(&storage, directory, path).await, b"geometry");
    }
}

#[tokio::test]
async fn a_new_revision_gets_a_distinct_native_copy_and_replaces_only_the_manifest_entry() {
    let storage = Rustfs::start().await;
    let case = Library::start(&storage).await;
    let info = status(&case.api, case.id, case.writer).await;
    let directory = ready_directory(&info, &case.imported["location_id"]);
    let first = upload(Uuid::new_v4(), "print.gcode", b"G28\n", None);
    let saved = case.save(first, 201).await;
    let id = &saved["file_id"];
    let before = manifest(&storage, directory).await;
    let original = file(&before, id);
    let path = "Sliced/print.gcode";
    assert_eq!(original["path"], path);
    assert_eq!(object(&storage, directory, path).await, b"G28\n");

    let parent = uuid(&saved["revision_id"]);
    let bytes = b"G28\r\nG1 X20\r\n";
    let edit = upload(Uuid::new_v4(), "print.gcode", bytes, Some(parent));
    let latest = case.save(edit, 201).await;
    let after = manifest(&storage, directory).await;
    assert_eq!(after["files"].as_array().unwrap().len(), 2);
    let revised = file(&after, id);
    assert_eq!(revised["revision_id"], latest["revision_id"]);
    assert_eq!(revised["parent_revision_id"], saved["revision_id"]);
    assert_eq!(revised["file_name"], "print.gcode");
    assert_eq!(revised["size"], bytes.len());
    assert_eq!(revised["sha256"], hex::encode(Sha256::digest(bytes)));
    let new_path = revised["path"].as_str().unwrap();
    assert_ne!(new_path, path);
    assert_eq!(folder_and_extension(new_path), ("Sliced", "gcode"));
    assert_eq!(object(&storage, directory, new_path).await, bytes);
    assert_eq!(object(&storage, directory, path).await, b"G28\n");

    let inputs = json!({
        "revision_ids": [case.imported["revision_id"]], "tool": "Slicer", "settings": "plate 1"
    });
    let annotate = format!("revisions/{}/inputs", uuid(&latest["revision_id"]));
    case.put(&annotate, inputs.clone(), 200).await;
    let annotated = manifest(&storage, directory).await;
    let sliced = file(&annotated, id);
    assert_eq!(sliced["derivation"], inputs);
    assert_eq!(sliced["path"], new_path);
    assert_eq!(attachment(&case.api, case.id, case.writer).await, annotated);
}

#[tokio::test]
async fn a_blocked_manifest_does_not_release_a_native_copy_for_reuse() {
    let storage = Rustfs::start().await;
    let case = Library::start(&storage).await;
    let info = status(&case.api, case.id, case.writer).await;
    let directory = ready_directory(&info, &case.imported["location_id"]);
    let key = format!("{directory}/project.json");
    let original = object(&storage, directory, "project.json").await;
    overwrite_blob(&storage, &key, ByteStream::from_static(b"not a manifest")).await;
    let notes = |data: &'static [u8], parent| upload(Uuid::new_v4(), "notes.txt", data, parent);
    let saved = case.save(notes(b"one", None), 201).await;
    let pending = status(&case.api, case.id, case.writer).await;
    assert_eq!(pending["ready"], false);
    assert_eq!(pending["files"], json!([]));
    assert_eq!(
        object(&storage, directory, "Documents/notes.txt").await,
        b"one"
    );
    case.save(notes(b"two", Some(uuid(&saved["revision_id"]))), 201)
        .await;
    overwrite_blob(&storage, &key, original.into()).await;
    let added = case.save(notes(b"three", None), 201).await;
    let current = status(&case.api, case.id, case.writer).await;
    assert_eq!(current["ready"], true);
    let published = manifest(&storage, directory).await;
    assert_ne!(
        file(&published, &added["file_id"])["path"],
        "Documents/notes.txt"
    );
    assert_eq!(
        object(&storage, directory, "Documents/notes.txt").await,
        b"one"
    );
}

#[tokio::test]
async fn a_duplicate_name_never_reclaims_an_older_working_path() {
    let storage = Rustfs::start().await;
    let case = Library::start(&storage).await;
    let info = status(&case.api, case.id, case.writer).await;
    let directory = ready_directory(&info, &case.imported["location_id"]);
    let upload_notes =
        |body: &'static [u8], parent| upload(Uuid::new_v4(), "notes.txt", body, parent);
    let first = case.save(upload_notes(b"one", None), 201).await;
    let other = case.save(upload_notes(b"two", None), 201).await;
    let second = manifest(&storage, directory).await;
    let path = &file(&second, &other["file_id"])["path"];
    assert_ne!(path, "Documents/notes.txt");
    let parent = uuid(&first["revision_id"]);
    case.save(upload_notes(b"new", Some(parent)), 201).await;
    let third = case.save(upload_notes(b"three", None), 201).await;
    let latest = manifest(&storage, directory).await;
    assert_eq!(file(&latest, &other["file_id"])["path"], *path);
    assert_eq!(
        object(&storage, directory, "Documents/notes.txt").await,
        b"one"
    );
    let current = file(&latest, &third["file_id"])["path"].as_str().unwrap();
    assert_eq!(object(&storage, directory, current).await, b"three");
}

#[tokio::test]
async fn support_folder_defaults_are_per_project_not_per_server_restart() {
    let storage = Rustfs::start().await;
    let config = storage.config_with_folders(
        &storage.bucket,
        &storage.server.endpoint,
        json!({}),
        json!({"documents":"Manuals"}),
    );
    let api = Api::start(config).await;
    let writer = Uuid::new_v4();
    let upload_project = || form(Uuid::new_v4(), "Desk bracket", SOURCE, fixture());
    let saved = response_json(api.import(writer, upload_project()).await, 201).await;
    let old = project_id(&saved);
    let case = Library {
        api: Api::start_on(api.database.clone(), storage.config()).await,
        writer,
        id: old,
        imported: saved,
    };
    let info = status(&case.api, old, writer).await;
    let directory = ready_directory(&info, &case.imported["location_id"]);
    let notes = upload(Uuid::new_v4(), "notes.txt", b"build", None);
    let receipt = case.save(notes, 201).await;
    let published = manifest(&storage, directory).await;
    assert_eq!(
        file(&published, &receipt["file_id"])["path"],
        "Manuals/notes.txt"
    );
    let fresh = response_json(case.api.import(writer, upload_project()).await, 201).await;
    let fresh = status(&case.api, project_id(&fresh), writer).await;
    assert_ne!(fresh["directory"], info["directory"]);
}

#[tokio::test]
async fn project_attachments_are_native_files_in_their_kind_folders() {
    let storage = Rustfs::start().await;
    let case = Library::start(&storage).await;
    let info = status(&case.api, case.id, case.writer).await;
    let directory = ready_directory(&info, &case.imported["location_id"]);
    for (folder, name, bytes) in [
        ("Documents", "notes.txt", &b"read me\r\n"[..]),
        ("Images", "photo.jpg", b"\xff\xd8\xff\xd9"),
        ("Extras", "part.custom", b"\0\xffdata"),
    ] {
        let save = upload(Uuid::new_v4(), name, bytes, None);
        let receipt = case.save(save, 201).await;
        let published = manifest(&storage, directory).await;
        let entry = file(&published, &receipt["file_id"]);
        let path = format!("{folder}/{name}");
        assert_eq!(entry["path"], path);
        assert_eq!(object(&storage, directory, &path).await, bytes);
    }
}

#[tokio::test]
async fn moving_republishes_from_immutable_bytes_and_leaves_external_edits_at_the_source() {
    let storage = Rustfs::start().await;
    let case = LibraryMove::start(&storage, &storage.server.endpoint).await;
    let id = project_id(&case.project);
    let source = &case.project["location_id"];
    let info = status(&case.api, id, case.writer).await;
    let directory = ready_directory(&info, source);
    let plate = format!("Plates/{FILE_NAME}");
    let original = manifest(&storage, directory).await;

    let moved = case
        .move_to(case.writer, &case.project, &case.archive, 200)
        .await;
    let info = status(&case.api, id, case.writer).await;
    let root = case.root.path().join(ready_directory(&info, &case.archive));
    assert_eq!(fs::read(root.join(&plate)).await.unwrap(), fixture());
    assert_eq!(
        disk_manifest(&root).await,
        attachment(&case.api, id, case.writer).await
    );
    assert_eq!(manifest(&storage, directory).await, original);
    assert_eq!(object(&storage, directory, &plate).await, fixture());

    let saved = response_json(case.save_step(Uuid::new_v4(), None, b"cad").await, 201).await;
    let path = "Models/mount.step";
    let on_disk = disk_manifest(&root).await;
    assert_eq!(file(&on_disk, &saved["file_id"])["path"], path);
    assert_eq!(fs::read(root.join(path)).await.unwrap(), b"cad");
    fs::write(root.join(path), b"work in progress")
        .await
        .unwrap();
    let download = case.step_download(&saved).await;
    assert_eq!(download.status(), 200);
    assert_eq!(download.bytes().await.unwrap(), &b"cad"[..]);

    case.move_to(case.writer, &moved, source, 200).await;
    let returned = status(&case.api, id, case.writer).await;
    let destination = ready_directory(&returned, source);
    let restored = manifest(&storage, destination).await;
    assert_eq!(
        file(&restored, &saved["file_id"])["revision_id"],
        saved["revision_id"]
    );
    assert_eq!(object(&storage, destination, path).await, b"cad");
    assert_eq!(
        fs::read(root.join(path)).await.unwrap(),
        b"work in progress"
    );
    assert_eq!(disk_manifest(&root).await, on_disk);
}

#[tokio::test]
async fn blocked_publication_preserves_a_foreign_file_until_a_writer_retries() {
    let storage = Rustfs::start().await;
    let case = LibraryMove::start(&storage, &storage.server.endpoint).await;
    let id = project_id(&case.project);
    case.move_to(case.writer, &case.project, &case.archive, 200)
        .await;
    let info = status(&case.api, id, case.writer).await;
    let directory = ready_directory(&info, &case.archive);
    let root = case.root.path().join(directory);
    let before = disk_manifest(&root).await;
    fs::create_dir_all(root.join("Models")).await.unwrap();
    let blocked = root.join("Models/mount.step");
    fs::write(&blocked, b"someone else's CAD").await.unwrap();

    let saved = response_json(case.save_step(Uuid::new_v4(), None, b"new CAD").await, 201).await;
    let pending = status(&case.api, id, case.writer).await;
    assert_eq!(pending["ready"], false);
    case.api.prepare_directory(id, case.writer, 409).await;
    assert_eq!(fs::read(&blocked).await.unwrap(), b"someone else's CAD");
    assert_eq!(disk_manifest(&root).await, before);
    assert_eq!(
        case.step_download(&saved).await.bytes().await.unwrap(),
        &b"new CAD"[..]
    );

    // Same database, but the archive mount is not configured on this instance.
    let offline = Api::start_on(case.api.database.clone(), storage.config()).await;
    offline.prepare_directory(id, case.writer, 503).await;
    fs::rename(&blocked, root.join("Models/personal.step"))
        .await
        .unwrap();
    let result = case.api.prepare_directory(id, case.writer, 200).await;
    assert_eq!(ready_directory(&result, &case.archive), directory);
    assert_eq!(status(&case.api, id, case.writer).await, result);
    let published = disk_manifest(&root).await;
    let entry = file(&published, &saved["file_id"]);
    assert_eq!(entry["revision_id"], saved["revision_id"]);
    assert_eq!(entry["path"], "Models/mount.step");
    assert_eq!(fs::read(&blocked).await.unwrap(), b"new CAD");
    assert_eq!(attachment(&case.api, id, case.writer).await, published);
}

#[tokio::test]
async fn members_can_read_but_only_a_writer_can_retry_a_blocked_rustfs_publication() {
    let storage = Rustfs::start().await;
    let case = Library::start(&storage).await;
    let reader = lineage::add_reader(&case).await;
    let stranger = Uuid::new_v4();
    let info = status(&case.api, case.id, reader).await;
    let directory = ready_directory(&info, &case.imported["location_id"]);
    let original = manifest(&storage, directory).await;
    assert_eq!(attachment(&case.api, case.id, reader).await, original);
    for route in ["working-directory", "project.json"] {
        let path = format!("/{}/{route}", case.id);
        response_json(case.api.get(&path, None).await, 401).await;
        response_json(case.api.get(&path, Some(stranger)).await, 404).await;
    }
    let path = "Documents/notes.txt";
    let key = format!("{directory}/{path}");
    overwrite_blob(&storage, &key, ByteStream::from_static(b"private notes")).await;
    let notes = upload(Uuid::new_v4(), "notes.txt", b"published notes", None);
    let saved = case.save(notes, 201).await;
    let pending = status(&case.api, case.id, reader).await;
    assert_eq!(pending["ready"], false);
    case.api.prepare_directory(case.id, case.writer, 409).await;
    assert_eq!(object(&storage, directory, path).await, b"private notes");
    assert_eq!(manifest(&storage, directory).await, original);

    storage
        .s3
        .delete_object()
        .bucket(&storage.bucket)
        .key(key)
        .send()
        .await
        .unwrap();
    for profile in [reader, stranger] {
        case.api.prepare_directory(case.id, profile, 404).await;
    }
    assert_eq!(manifest(&storage, directory).await, original);
    let result = case.api.prepare_directory(case.id, case.writer, 200).await;
    assert_eq!(
        ready_directory(&result, &case.imported["location_id"]),
        directory
    );
    let published = manifest(&storage, directory).await;
    assert_ne!(published["generation"], original["generation"]);
    assert_eq!(file(&published, &saved["file_id"])["path"], path);
    assert_eq!(object(&storage, directory, path).await, b"published notes");
    assert_eq!(attachment(&case.api, case.id, reader).await, published);
}
