use super::revisions::{Library, file, upload, uuid};
use super::*;
use reqwest::Method;

impl Library {
    fn json_request(
        &self,
        profile: Uuid,
        method: Method,
        path: &str,
        body: Value,
    ) -> reqwest::RequestBuilder {
        let url = format!("{}/{}/{path}", self.api.endpoint, self.id);
        self.api
            .client
            .request(method, url)
            .header("X-Prism3D-Profile", profile.to_string())
            .json(&body)
    }

    async fn write_json(
        &self,
        profile: Uuid,
        method: Method,
        path: &str,
        body: Value,
        status: u16,
    ) -> Value {
        let response = self
            .json_request(profile, method, path, body)
            .send()
            .await
            .unwrap();
        response_json(response, status).await
    }

    pub(super) async fn put(&self, path: &str, body: Value, status: u16) -> Value {
        self.write_json(self.writer, Method::PUT, path, body, status)
            .await
    }

    pub(super) async fn create_model(&self, name: &str, status: u16) -> Value {
        let body = json!({"name": name});
        self.write_json(self.writer, Method::POST, "models", body, status)
            .await
    }
}

fn inputs(ids: &[Uuid]) -> Value {
    json!({"revision_ids": ids, "tool": null, "settings": null})
}

#[tokio::test]
async fn named_models_group_files_without_changing_their_history() {
    let storage = Rustfs::start().await;
    let case = Library::start(&storage).await;
    let initial = case.files(case.writer).await;
    let imported = &initial["files"][0];
    let first = uuid(&imported["model_id"]);
    assert_eq!(initial["models"], json!([{"id": first, "name": "Model 1"}]));
    assert_eq!(
        imported["revisions"][0].get("derivation"),
        Some(&Value::Null)
    );

    let model = case.create_model("  Hinge  ", 201).await;
    let id = uuid(&model["id"]);
    assert_eq!(model, json!({"id": id, "name": "Hinge"}));
    let path = format!("models/{id}");
    case.create_model(" hinge ", 409).await;
    case.put(&path, json!({"name": " MODEL 1 "}), 409).await;
    for invalid in ["  ".to_owned(), "a".repeat(81)] {
        case.create_model(&invalid, 422).await;
        case.put(&path, json!({"name": invalid}), 422).await;
    }

    let source = upload(Uuid::new_v4(), "hinge.step", b"cad", None);
    let source = case
        .save(source.text("model_id", id.to_string()), 201)
        .await;
    let renamed = case.put(&path, json!({"name": "  Pivot "}), 200).await;
    assert_eq!(renamed, json!({"id": id, "name": "Pivot"}));
    let file_id = uuid(&imported["id"]);
    let path = format!("files/{file_id}/model");
    case.put(&path, json!({}), 422).await;
    assert_eq!(
        case.files(case.writer).await["files"][0]["model_id"],
        first.to_string()
    );
    let joined = case.put(&path, json!({"model_id": id}), 200).await;
    assert_eq!(joined, json!({"file_id": file_id, "model_id": id}));
    let grouped = case.files(case.writer).await;
    assert!(grouped["models"].as_array().unwrap().contains(&renamed));
    for key in [&imported["id"], &source["file_id"]] {
        assert_eq!(file(&grouped, key)["model_id"], model["id"]);
    }
    let detached = case.put(&path, json!({"model_id": null}), 200).await;
    assert_eq!(detached, json!({"file_id": file_id, "model_id": null}));
    let listing = case.files(case.writer).await;
    let ungrouped = file(&listing, &imported["id"]);
    assert_eq!(ungrouped.get("model_id"), Some(&Value::Null));
    assert_eq!(ungrouped["revisions"], imported["revisions"]);
    assert_eq!(file(&listing, &source["file_id"])["model_id"], model["id"]);
    let detail = case
        .api
        .get(&format!("/{}", case.id), Some(case.writer))
        .await;
    assert_eq!(
        response_json(detail, 200).await["revision_id"],
        case.imported["revision_id"]
    );
    originals::assert_bytes(&case.api, case.writer, &case.imported, &fixture()).await;
}

#[tokio::test]
async fn branches_share_a_parent_but_keep_their_exact_inputs_after_later_saves() {
    let storage = Rustfs::start().await;
    let case = Library::start(&storage).await;
    let plate = uuid(&case.imported["revision_id"]);
    let source = upload(Uuid::new_v4(), "pin.step", b"pin", None);
    let source = case.save(source, 201).await;
    let pin = uuid(&source["revision_id"]);
    let root = upload(Uuid::new_v4(), "plate.gcode", b"draft", None);
    let root = case.save(root, 201).await;
    let parent = uuid(&root["revision_id"]);
    let branch = |bytes: &[u8], trace: &Value| {
        upload(Uuid::new_v4(), "plate.gcode", bytes, Some(parent))
            .text("derivation", trace.to_string())
    };
    let both = json!({
        "revision_ids": [plate, pin], "tool": "Slicer 2.1", "settings": "plate=2; infill=15%"
    });
    let combined = case.save(branch(b"combined", &both), 201).await;
    let single = case.save(branch(b"single", &inputs(&[plate])), 201).await;
    let later = upload(Uuid::new_v4(), "pin.step", b"larger pin", Some(pin));
    case.save(later, 201).await;

    let listing = case.files(case.writer).await;
    let output = file(&listing, &root["file_id"]);
    assert_eq!(output.get("model_id"), Some(&Value::Null));
    let history = &output["revisions"];
    assert_eq!(history[0].get("derivation"), Some(&Value::Null));
    for (index, receipt) in [(1, combined), (2, single)] {
        assert_eq!(history[index]["id"], receipt["revision_id"]);
        assert_eq!(history[index]["parent_revision_id"], root["revision_id"]);
    }
    let trace = &history[1]["derivation"];
    let ids = trace["revision_ids"].as_array().unwrap();
    assert_eq!(ids.len(), 2);
    assert!(ids.contains(&json!(plate)) && ids.contains(&json!(pin)));
    assert_eq!(trace["tool"], both["tool"]);
    assert_eq!(trace["settings"], both["settings"]);
    assert_eq!(history[2]["derivation"], inputs(&[plate]));
}

#[tokio::test]
async fn a_save_retry_matches_original_associations_not_the_current_model() {
    let storage = Rustfs::start().await;
    let case = Library::start(&storage).await;
    let first = uuid(&case.files(case.writer).await["models"][0]["id"]);
    let second = uuid(&case.create_model("Pin", 201).await["id"]);
    let plate = uuid(&case.imported["revision_id"]);
    let cad = upload(Uuid::new_v4(), "pin.step", b"pin", None);
    let pin = uuid(&case.save(cad, 201).await["revision_id"]);
    let trace = json!({"revision_ids": [plate], "tool": "Mesh export", "settings": "object=2"});
    let save_id = Uuid::new_v4();
    let request = |model: Uuid, derivation: &Value| {
        upload(save_id, "pin.stl", b"mesh", None)
            .text("model_id", model.to_string())
            .text("derivation", derivation.to_string())
    };
    let receipt = case.save(request(first, &trace), 201).await;
    let file_id = uuid(&receipt["file_id"]);
    let path = format!("files/{file_id}/model");
    case.put(&path, json!({"model_id": second}), 200).await;
    assert_eq!(case.save(request(first, &trace), 200).await, receipt);
    case.save(request(second, &trace), 409).await;
    for (field, value) in [
        ("revision_ids", json!([pin])),
        ("tool", json!("Other")),
        ("settings", json!("object=1")),
    ] {
        let mut changed = trace.clone();
        changed[field] = value;
        case.save(request(first, &changed), 409).await;
    }
    let listing = case.files(case.writer).await;
    let mesh = file(&listing, &receipt["file_id"]);
    assert_eq!(mesh["model_id"], json!(second));
    assert_eq!(mesh["revisions"].as_array().unwrap().len(), 1);
    assert_eq!(mesh["revisions"][0]["derivation"], trace);
}

#[tokio::test]
async fn existing_revisions_accept_inputs_once_and_reject_indirect_cycles() {
    let storage = Rustfs::start().await;
    let case = Library::start(&storage).await;
    let plate = uuid(&case.imported["revision_id"]);
    let initial = case.files(case.writer).await;
    let token = Uuid::new_v4();
    let request = || upload(token, "part.stl", b"mesh", None);
    let mesh = case.save(request(), 201).await;
    let mesh_id = uuid(&mesh["revision_id"]);
    let sliced = upload(Uuid::new_v4(), "part.gcode", b"sliced", None)
        .text("derivation", inputs(&[mesh_id]).to_string());
    let sliced = uuid(&case.save(sliced, 201).await["revision_id"]);
    let path = format!("revisions/{mesh_id}/inputs");
    let trace = json!({
        "revision_ids": [plate], "tool": "t".repeat(120), "settings": "s".repeat(1024)
    });
    case.put(&path, trace.clone(), 200).await;
    case.put(&path, trace.clone(), 200).await;
    assert_eq!(case.save(request(), 200).await, mesh);
    case.save(request().text("derivation", trace.to_string()), 409)
        .await;
    case.put(&path, inputs(&[plate]), 409).await;
    let cycle = format!("revisions/{plate}/inputs");
    case.put(&cycle, inputs(&[sliced]), 409).await;
    let listing = case.files(case.writer).await;
    let saved = &file(&listing, &mesh["file_id"])["revisions"][0];
    assert_eq!(saved["derivation"], trace);
    let original = &initial["files"][0];
    assert_eq!(file(&listing, &original["id"]), original);
}

#[tokio::test]
async fn concurrent_input_records_cannot_make_a_cycle_through_an_edit() {
    let storage = Rustfs::start().await;
    let case = Library::start(&storage).await;
    let first = uuid(&case.imported["revision_id"]);
    let edit = upload(Uuid::new_v4(), FILE_NAME, &fixture(), Some(first));
    let next = uuid(&case.save(edit, 201).await["revision_id"]);
    let part = upload(Uuid::new_v4(), "body.step", b"body", None);
    let part = uuid(&case.save(part, 201).await["revision_id"]);
    let record = |revision: Uuid, input: Uuid| {
        let path = format!("revisions/{revision}/inputs");
        case.json_request(case.writer, Method::PUT, &path, inputs(&[input]))
            .send()
    };
    let (a, b) = tokio::join!(record(first, part), record(part, next));
    let mut statuses = [a.unwrap().status().as_u16(), b.unwrap().status().as_u16()];
    statuses.sort_unstable();
    assert_eq!(statuses, [200, 409]);
}

#[tokio::test]
async fn invalid_and_cross_project_references_leave_both_projects_unchanged() {
    let storage = Rustfs::start().await;
    let case = Library::start(&storage).await;
    let plate = uuid(&case.imported["revision_id"]);
    let mesh = upload(Uuid::new_v4(), "part.stl", b"mesh", None);
    let mesh = case.save(mesh, 201).await;
    let parent = uuid(&mesh["revision_id"]);
    let child = || upload(Uuid::new_v4(), "part.stl", b"new", Some(parent));
    let next = uuid(&case.save(child(), 201).await["revision_id"]);
    let path = format!("revisions/{next}/inputs");
    let before = case.files(case.writer).await;
    let model = uuid(&before["models"][0]["id"]);
    case.save(child().text("model_id", model.to_string()), 422)
        .await;
    case.save(child().text("derivation", "not JSON"), 422).await;
    let local_file = uuid(&mesh["file_id"]);
    let assignment = format!("files/{local_file}/model");
    case.put(&assignment, json!({"model_id": "bad"}), 422).await;
    let too_many: Vec<_> = (0..33).map(|_| Uuid::new_v4()).collect();
    for invalid in [
        inputs(&[]),
        inputs(&too_many),
        inputs(&[plate, plate]),
        inputs(&[parent]),
        json!({"revision_ids": ["bad"]}),
        json!({"revision_ids": [plate], "tool": "t".repeat(121)}),
        json!({"revision_ids": [plate], "settings": "s".repeat(1025)}),
    ] {
        case.save(child().text("derivation", invalid.to_string()), 422)
            .await;
        case.put(&path, invalid, 422).await;
    }

    let other = form(Uuid::new_v4(), "Other", SOURCE, fixture());
    let other = response_json(case.api.import(case.writer, other).await, 201).await;
    let other_path = format!("/{}/files", uuid(&other["id"]));
    let read_other = || case.api.get(&other_path, Some(case.writer));
    let foreign = response_json(read_other().await, 200).await;
    let foreign_model = uuid(&foreign["models"][0]["id"]);
    let foreign_file = uuid(&foreign["files"][0]["id"]);
    let foreign_revision = uuid(&other["revision_id"]);
    let mixed = inputs(&[plate, foreign_revision]);
    case.save(child().text("derivation", mixed.to_string()), 404)
        .await;
    case.put(&path, mixed, 404).await;
    let new = upload(Uuid::new_v4(), "another.stl", b"other", None);
    case.save(new.text("model_id", foreign_model.to_string()), 404)
        .await;
    for (file, group) in [(local_file, foreign_model), (foreign_file, model)] {
        let path = format!("files/{file}/model");
        case.put(&path, json!({"model_id": group}), 404).await;
    }
    let rename = format!("models/{foreign_model}");
    case.put(&rename, json!({"name": "Changed"}), 404).await;
    let target = format!("revisions/{foreign_revision}/inputs");
    case.put(&target, inputs(&[plate]), 404).await;
    assert_eq!(case.files(case.writer).await, before);
    assert_eq!(response_json(read_other().await, 200).await, foreign);
}

pub(super) async fn add_reader(case: &Library) -> Uuid {
    let reader = Uuid::new_v4();
    sqlx::query(
        "insert into project_members (project_id, profile_id, access) values ($1,$2,'read')",
    )
    .bind(case.id)
    .bind(reader)
    .execute(case.api.pool())
    .await
    .unwrap();
    reader
}

#[tokio::test]
async fn readers_see_models_and_inputs_but_cannot_change_them() {
    let storage = Rustfs::start().await;
    let case = Library::start(&storage).await;
    let reader = add_reader(&case).await;
    let plate = uuid(&case.imported["revision_id"]);
    let source = upload(Uuid::new_v4(), "part.step", b"source", None);
    let source = uuid(&case.save(source, 201).await["revision_id"]);
    let export = || {
        upload(Uuid::new_v4(), "part.stl", b"mesh", None)
            .text("derivation", inputs(&[source]).to_string())
    };
    let mesh = case.save(export(), 201).await;
    let before = case.files(case.writer).await;
    assert_eq!(case.files(reader).await, before);
    let model = uuid(&before["models"][0]["id"]);
    let rename = format!("models/{model}");
    let group = format!("files/{}/model", uuid(&mesh["file_id"]));
    let derive = format!("revisions/{plate}/inputs");
    for profile in [reader, Uuid::new_v4()] {
        for (method, path, body) in [
            (Method::POST, "models", json!({"name": "New"})),
            (Method::PUT, &rename, json!({"name": "Other"})),
            (Method::PUT, &group, json!({"model_id": model})),
            (Method::PUT, &derive, inputs(&[source])),
        ] {
            case.write_json(profile, method, path, body, 404).await;
        }
        let response = case
            .post(case.id, export())
            .header("X-Prism3D-Profile", profile.to_string())
            .header("X-Prism3D-Upload", "1")
            .send()
            .await
            .unwrap();
        response_json(response, 404).await;
    }
    assert_eq!(case.files(case.writer).await, before);
}
