use super::*;
use std::path::Path;
use tokio::fs;

fn by_kind<'a>(history: &'a Value, kind: &str) -> &'a Value {
    history["files"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["kind"] == kind)
        .unwrap_or_else(|| panic!("missing {kind} in {history}"))
}

fn trace(input: &Value) -> Value {
    json!({"revision_ids": [input], "tool": "Exporter", "settings": "scale=2"})
}

async fn edit(case: &Library, parent: &Value, name: &str, bytes: &[u8]) -> Value {
    let form = upload(
        Uuid::new_v4(),
        name,
        bytes,
        Some(uuid(&parent["revision_id"])),
    );
    case.save(form, 201).await
}

// The plate uses an older mesh, which uses an older CAD branch. Neither
// input can be recovered just by following the latest files' edit parents.
async fn save_branches(case: &Library) -> Value {
    let model = case.create_model("Hinge", 201).await;
    let cad = upload(Uuid::new_v4(), "base.step", b"base", None)
        .text("model_id", uuid(&model["id"]).to_string());
    let base = case.save(cad, 201).await;
    let middle = edit(case, &base, "middle.step", b"middle").await;
    let input = edit(case, &middle, "input.step", b"old CAD").await;
    edit(case, &base, "current.step", b"saved CAD").await;

    let mesh = upload(Uuid::new_v4(), "base.stl", b"mesh", None);
    let mesh = case.save(mesh, 201).await;
    let parent = Some(uuid(&mesh["revision_id"]));
    let exported = upload(Uuid::new_v4(), "export.stl", b"old mesh", parent)
        .text("derivation", trace(&input["revision_id"]).to_string());
    let exported = case.save(exported, 201).await;
    edit(case, &mesh, "current.stl", b"saved mesh").await;

    let parent = Some(uuid(&case.imported["revision_id"]));
    let plate = upload(Uuid::new_v4(), "saved.3mf", &fixture(), parent)
        .text("derivation", trace(&exported["revision_id"]).to_string());
    case.save(plate, 201).await;
    case.files(case.writer).await
}

fn assert_capture(detail: &Value, history: &Value, project: &Value) {
    assert_eq!(detail["project_id"], project["id"]);
    for field in ["title", "source_url", "creator", "license"] {
        assert_eq!(detail.get(field), Some(&project[field]), "{field}");
    }
    assert_eq!(detail["generation"], history["generation"]);
    assert_eq!(detail["file_count"], 3);
    assert_eq!(detail["files"].as_array().unwrap().len(), 3);
    assert_eq!(detail["dependencies"].as_array().unwrap().len(), 6);
    for model in history["models"].as_array().unwrap() {
        assert!(detail["models"].as_array().unwrap().contains(model));
    }
    for source in history["files"].as_array().unwrap() {
        assert_captured_file(detail, source);
    }
}

fn assert_captured_file(detail: &Value, source: &Value) {
    let dependencies = detail["dependencies"].as_array().unwrap();
    let revisions = source["revisions"].as_array().unwrap();
    for (index, revision) in revisions.iter().enumerate() {
        let entry = json!({
            "id": source["id"], "kind": source["kind"], "model_id": source["model_id"],
            "revision_id": revision["id"], "revision_number": index + 1,
            "file_name": revision["file_name"], "origin": revision["origin"],
            "attribution": revision["attribution"],
            "size": revision["size"], "sha256": revision["sha256"],
            "parent_revision_id": revision["parent_revision_id"], "derivation": revision["derivation"]
        });
        if index + 1 == revisions.len() {
            assert_eq!(file(detail, &source["id"]), &entry);
        } else {
            assert!(
                dependencies.contains(&entry),
                "missing {entry} in {dependencies:?}"
            );
        }
    }
}

async fn change_source(case: &Library, detail: &Value) {
    let cad = by_kind(detail, "exchange");
    let rename = format!("models/{}", uuid(&cad["model_id"]));
    case.put(&rename, json!({"name": "Changed"}), 200).await;
    let assign = format!("files/{}/model", uuid(&cad["id"]));
    case.put(&assign, json!({"model_id": null}), 200).await;
    let notes = upload(Uuid::new_v4(), "later.txt", b"later", None);
    let later = case.save(notes, 201).await;
    let inputs = format!("revisions/{}/inputs", uuid(&cad["revision_id"]));
    case.put(&inputs, trace(&later["revision_id"]), 200).await;
    edit(case, cad, "later.step", b"later CAD").await;

    let source = case.files(case.writer).await;
    let revisions = &by_kind(&source, "exchange")["revisions"];
    assert_eq!(revisions[3]["derivation"], trace(&later["revision_id"]));
    assert_eq!(revisions[4]["retention"], "kept");
    for key in ["files", "dependencies"] {
        for entry in detail[key].as_array().unwrap() {
            let history = file(&source, &entry["id"])["revisions"].as_array().unwrap();
            let saved = history
                .iter()
                .find(|r| r["id"] == entry["revision_id"])
                .unwrap();
            assert_eq!(saved["retention"], "protected", "{saved}");
        }
    }
}

async fn restore_once(case: &Library, path: &str, moved: &Value) -> Uuid {
    let route = format!("{path}/restore");
    post(case, &route, &restore(&case.imported), 409).await;
    let mut request = restore(moved);
    let receipt = concurrent_retries(case, &route, &request).await;
    assert_eq!(post(case, &route, &request, 200).await, receipt);
    request["title"] = json!("Different");
    post(case, &route, &request, 409).await;
    let list = response_json(case.api.get("", Some(case.writer)).await, 200).await;
    let ids: Vec<_> = list["projects"]
        .as_array()
        .unwrap()
        .iter()
        .map(project_id)
        .collect();
    assert_eq!(ids.len(), 2);
    assert!(ids.contains(&case.id));
    let copy = ids
        .into_iter()
        .find(|id| *id != case.id)
        .expect("restored project");
    assert_eq!(receipt, json!({"project_id": copy}));
    copy
}

async fn assert_private_copy(case: &Library, copy: Uuid, owner: Uuid, reader: Uuid, moved: &Value) {
    let path = format!("/{copy}");
    for profile in [owner, reader] {
        response_json(case.api.get(&path, Some(profile)).await, 404).await;
    }
    let project = response_json(case.api.get(&path, Some(case.writer)).await, 200).await;
    assert_eq!(project["title"], "Desk bracket copy");
    assert_eq!(project["location_id"], moved["location_id"]);
    assert_eq!(project["can_move"], true);
    assert_eq!(project["file_count"], 3);
    assert_eq!(project["source_url"], SOURCE);
    assert_ne!(project["revision_id"], moved["revision_id"]);
    originals::assert_bytes(&case.api, case.writer, &project, &fixture()).await;
    let listing = case
        .api
        .get(&format!("{path}/snapshots"), Some(case.writer))
        .await;
    assert_eq!(response_json(listing, 200).await["snapshots"], json!([]));
}

fn revision<'a>(file: &'a Value, name: &str) -> &'a Value {
    file["revisions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["file_name"] == name)
        .unwrap_or_else(|| panic!("missing {name} in {file}"))
}

fn assert_new_ids(restored: &Value, history: &Value) {
    assert_eq!(restored["files"].as_array().unwrap().len(), 3);
    let models = restored["models"].as_array().unwrap();
    assert_eq!(models.len(), 2);
    let mesh = by_kind(restored, "mesh");
    assert_eq!(mesh.get("model_id"), Some(&Value::Null));
    for (kind, name) in [("exchange", "Hinge"), ("print", "Model 1")] {
        let entry = by_kind(restored, kind);
        let model = uuid(&entry["model_id"]);
        assert!(models.contains(&json!({"id": model, "name": name})));
        assert_ne!(entry["model_id"], by_kind(history, kind)["model_id"]);
    }
    for kind in ["exchange", "mesh", "print"] {
        let source = by_kind(history, kind);
        let target = by_kind(restored, kind);
        assert_ne!(uuid(&source["id"]), uuid(&target["id"]));
        let revisions = source["revisions"].as_array().unwrap();
        assert_eq!(
            target["revisions"].as_array().unwrap().len(),
            revisions.len()
        );
        for old in revisions {
            let new = revision(target, old["file_name"].as_str().unwrap());
            assert_ne!(uuid(&new["id"]), uuid(&old["id"]));
            assert_eq!(new["sha256"], old["sha256"]);
            assert_eq!(new["size"], old["size"]);
        }
    }
}

async fn assert_restored_files(case: &Library, copy: Uuid, history: &Value) {
    let listing = case
        .api
        .get(&format!("/{copy}/files"), Some(case.writer))
        .await;
    let restored = response_json(listing, 200).await;
    assert_new_ids(&restored, history);
    let cad = by_kind(&restored, "exchange");
    let mesh = by_kind(&restored, "mesh");
    let plate = by_kind(&restored, "print");
    let input = revision(cad, "input.step");
    let exported = revision(mesh, "export.stl");
    assert_eq!(
        input["parent_revision_id"],
        revision(cad, "middle.step")["id"]
    );
    assert_eq!(exported["derivation"], trace(&input["id"]));
    assert_eq!(
        revision(plate, "saved.3mf")["derivation"],
        trace(&exported["id"])
    );
    assert_eq!(
        revision(cad, "current.step").get("derivation"),
        Some(&Value::Null)
    );
    for (entry, bytes) in [
        (input, b"old CAD".as_slice()),
        (exported, b"old mesh"),
        (revision(cad, "current.step"), b"saved CAD"),
        (revision(mesh, "current.stl"), b"saved mesh"),
    ] {
        let url = format!("/{copy}/revisions/{}/download", uuid(&entry["id"]));
        let response = case.api.get(&url, Some(case.writer)).await;
        assert_eq!(response.status(), 200);
        assert_eq!(response.bytes().await.unwrap(), bytes);
    }
}

async fn assert_working_copy(directory: &Path, copy: Uuid) {
    let manifest = working::disk_manifest(directory).await;
    assert_eq!(uuid(&manifest["project_id"]), copy);
    assert_eq!(manifest["files"].as_array().unwrap().len(), 3);
    let package = fixture();
    for (kind, name, bytes) in [
        ("exchange", "current.step", b"saved CAD".as_slice()),
        ("mesh", "current.stl", b"saved mesh"),
        ("print", "saved.3mf", &package),
    ] {
        let entry = by_kind(&manifest, kind);
        assert_eq!(entry["file_name"], name);
        let path = directory.join(entry["path"].as_str().unwrap());
        assert_eq!(fs::read(path).await.unwrap(), bytes);
    }
}

#[tokio::test]
async fn restore_at_the_current_location_copies_only_frozen_files_and_their_inputs() {
    let storage = Rustfs::start().await;
    let setup = moves::LibraryMove::start(&storage, &storage.server.endpoint).await;
    let mut case = Library {
        id: project_id(&setup.project),
        api: setup.api,
        writer: setup.writer,
        imported: setup.project,
    };
    let history = save_branches(&case).await;
    let summary = post(&case, "snapshots", &snapshot(&history, "Assembly"), 201).await;
    let path = format!("snapshots/{}", uuid(&summary["id"]));
    let captured = get(&case, &path).await;
    assert_capture(&captured, &history, &case.imported);
    change_source(&case, &captured).await;
    let destination = json!({
        "source_id": case.imported["location_id"], "location_id": setup.archive,
        "location_revision": case.imported["location_revision"]
    });
    let moved = post(&case, "move", &destination, 200).await;
    let reader = lineage::add_reader(&case).await;
    case.writer = Uuid::new_v4();
    owner_sql!(
        case.api.pool(),
        sqlx::query(
            "insert into project_members (project_id, profile_id, access) values ($1,$2,'write')",
        )
        .bind(case.id)
        .bind(case.writer),
        execute
    )
    .unwrap();
    let source = working::status(&case.api, case.id, case.writer).await;
    let root = setup.root.path();
    let directory = root.join(working::ready_directory(&source, &setup.archive));
    let manifest = working::disk_manifest(&directory).await;
    let live = by_kind(&manifest, "exchange");
    let edited = directory.join(live["path"].as_str().unwrap());
    fs::write(&edited, b"unsaved work").await.unwrap();

    let copy = restore_once(&case, &path, &moved).await;
    assert_private_copy(&case, copy, setup.writer, reader, &moved).await;
    assert_restored_files(&case, copy, &history).await;
    let status = working::status(&case.api, copy, case.writer).await;
    let restored = root.join(working::ready_directory(&status, &setup.archive));
    assert_ne!(restored, directory);
    assert_working_copy(&restored, copy).await;
    assert_eq!(fs::read(edited).await.unwrap(), b"unsaved work");
    assert_eq!(working::disk_manifest(&directory).await, manifest);
    assert_eq!(get(&case, &path).await, captured);

    // A writer on both projects still has to address the right snapshot.
    let wrong = format!("/{copy}/{path}");
    response_json(case.api.get(&wrong, Some(case.writer)).await, 404).await;
    case.id = copy;
    post(&case, &format!("{path}/restore"), &restore(&moved), 404).await;
    let reused = snapshot(&case.files(case.writer).await, "Assembly");
    post(&case, "snapshots", &reused, 201).await;
}
