use super::revisions::{Library, file, upload, uuid};
use super::*;
use reqwest::Method;

#[path = "rights/review.rs"]
mod review;
pub(super) use review::declare;

const PROOF: &str = "Private permission letter 42";

fn permission() -> Value {
    json!({
        "basis":"permission",
        "evidence":{"granted_by":"Original designer","reference":PROOF},
        "uses":{"managed_storage":"allowed","editable_copy":"allowed","zip_export":"allowed",
                "remix":"allowed","restore":"allowed"}
    })
}

pub(super) fn selection(location: Uuid) -> Value {
    let initial = Uuid::new_v4();
    json!({
        "import_id":Uuid::new_v4(),"location_id":location,"storage_basis":"reviewed",
        "destination":{"type":"new","initial_entry_id":initial,"title":"Assembly"},
        "entries":[
            {"id":initial,"target":{"type":"initial_model"},
             "attribution":{"creator":"A","license":"My terms"},
             "permission":{"basis":"own_design","uses":{"managed_storage":"allowed",
                "editable_copy":"allowed","remix":"allowed","zip_export":"allowed","restore":"allowed"}}},
            {"id":Uuid::new_v4(),"target":{"type":"initial_model"},
             "attribution":{"creator":"B","profile_author":"C","license":"Permission by letter",
                "license_url":"https://example.org/terms","source_url":SOURCE},
             "permission":permission()}
        ]
    })
}

fn form_for(plan: &Value) -> Form {
    Form::new()
        .text("plan", plan.to_string())
        .part(
            uuid(&plan["entries"][0]["id"]).to_string(),
            Part::bytes(b"CAD".to_vec()).file_name("part.step"),
        )
        .part(
            uuid(&plan["entries"][1]["id"]).to_string(),
            Part::bytes(presentation::rich_fixture()).file_name("part.3mf"),
        )
}

pub(super) async fn submit(api: &Api, writer: Uuid, plan: &Value, status: u16) -> Value {
    response_json(grouped::send(api, writer, form_for(plan)).await, status).await
}

async fn start(storage: &Rustfs) -> (Api, Uuid, Value) {
    let api = Api::start(storage.config()).await;
    let writer = Uuid::new_v4();
    let plan = selection(local::location(&api, writer).await);
    (api, writer, plan)
}

pub(super) async fn open(api: Api, writer: Uuid, receipt: &Value) -> Library {
    let id = uuid(&receipt["project_id"]);
    let imported = response_json(api.get(&format!("/{id}"), Some(writer)).await, 200).await;
    Library {
        id,
        writer,
        api,
        imported,
    }
}

#[tokio::test]
async fn attribution_is_per_revision_and_private_evidence_is_not_exported() {
    let storage = Rustfs::start().await;
    let (api, writer, mut plan) = start(&storage).await;
    let receipt = submit(&api, writer, &plan, 201).await;
    assert_eq!(submit(&api, writer, &plan, 200).await, receipt);
    plan["entries"][1]["permission"]["evidence"]["reference"] = json!("different letter");
    submit(&api, writer, &plan, 409).await;
    let case = open(api, writer, &receipt).await;
    assert_eq!(case.imported["creator"], "A");
    let history = case.files(writer).await;
    let profile = &receipt["entries"][1];
    let revision = &file(&history, &profile["file_id"])["revisions"][0];
    let credit = &revision["attribution"];
    assert_eq!(credit["user"], plan["entries"][1]["attribution"]);
    assert_eq!(credit["embedded"]["creator"], "Embedded designer");
    assert_eq!(credit["embedded"]["license"], "Embedded license");
    assert_eq!(credit["method"], "device");
    assert!(credit["acquired_at"].is_string());
    assert_eq!(revision["permissions"]["basis"], "permission");
    assert!(!history.to_string().contains(PROOF));
    let id = snapshot_export::snapshot(&case.api, case.id, writer).await;
    let path = format!("/{}/snapshots/{id}", case.id);
    let snapshot = response_json(case.api.get(&path, Some(writer)).await, 200).await;
    assert_eq!(snapshot["zip_export"], "allowed");
    assert!(!snapshot.to_string().contains(PROOF));
    let response = case
        .api
        .get(&format!("{path}/download"), Some(writer))
        .await;
    let (manifest, _) = snapshot_export::unpack(response).await;
    let entry = file(&manifest, &profile["file_id"]);
    assert_eq!(entry["attribution"], *credit);
    assert!(!manifest.to_string().contains(PROOF));
    assert!(entry.get("permissions").is_none());
    let copy = restore(&case, id, 201).await;
    let path = format!("/{}/files", uuid(&copy["project_id"]));
    let restored = response_json(case.api.get(&path, Some(writer)).await, 200).await;
    let plate = restored["files"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["kind"] == "print")
        .unwrap();
    assert_eq!(plate["revisions"][0]["attribution"], *credit);
    assert_ne!(plate["revisions"][0]["id"], revision["id"]);
}

async fn restore(case: &Library, id: Uuid, status: u16) -> Value {
    let request = case.json_request(case.writer, Method::POST, &format!("snapshots/{id}/restore"),
        json!({"request_id":Uuid::new_v4(),"location_revision":case.imported["location_revision"],"title":"Copy"}));
    response_json(request.send().await.unwrap(), status).await
}

async fn assert_unused_destination(root: &std::path::Path) {
    // A newly registered root has exactly one marker. Both immutable blobs
    // and the working tree would be siblings of that file.
    let mut entries = tokio::fs::read_dir(root).await.unwrap();
    let marker = entries.next_entry().await.unwrap().unwrap();
    assert_eq!(marker.file_name(), ".prism3d-projects");
    assert!(entries.next_entry().await.unwrap().is_none());
}

#[tokio::test]
async fn reviewed_access_is_not_portable_to_another_audience_or_location() {
    let storage = Rustfs::start().await;
    let mut case = moves::LibraryMove::start(&storage, &storage.server.endpoint).await;
    let mut plan = selection(uuid(&case.project["location_id"]));
    plan["destination"]["initial_entry_id"] = plan["entries"][1]["id"].clone();
    let receipt = submit(&case.api, case.writer, &plan, 201).await;
    let project = uuid(&receipt["project_id"]);
    case.project = response_json(
        case.api
            .get(&format!("/{project}"), Some(case.writer))
            .await,
        200,
    )
    .await;
    assert_eq!(case.project["creator"], "B");
    assert_eq!(case.project["source_url"], SOURCE);
    let extra = case.save_step(Uuid::new_v4(), None, b"extra file").await;
    response_json(extra, 201).await;
    assert_unused_destination(case.root.path()).await;
    case.move_to(case.writer, &case.project, &case.archive, 403)
        .await;
    assert_unused_destination(case.root.path()).await;
    let library = Library {
        id: project_id(&case.project),
        api: case.api,
        writer: case.writer,
        imported: case.project,
    };
    let history = library.files(library.writer).await;
    let profile = file(&history, &receipt["entries"][1]["file_id"]);
    assert_eq!(profile["revisions"][0]["origin"], "attributed_import");
    let id = snapshot_export::snapshot(&library.api, library.id, library.writer).await;
    let path = format!("/{project}/snapshots/{id}");
    let reader = lineage::add_reader(&library).await;
    for actor in [reader, library.writer] {
        let detail = response_json(library.api.get(&path, Some(actor)).await, 200).await;
        assert_eq!(detail["zip_export"], "unknown");
        assert_eq!(detail["restore"], "unknown");
        assert!(!detail.to_string().contains(PROOF));
        response_json(
            library
                .api
                .get(&format!("{path}/download"), Some(actor))
                .await,
            403,
        )
        .await;
    }
    restore(&library, id, 403).await;
    library.create_model("Second model", 201).await;
    let status = working::status(&library.api, project, library.writer).await;
    assert_eq!(
        status["ready"], false,
        "do not republish a now-shared working directory"
    );
    library
        .api
        .prepare_directory(library.id, library.writer, 403)
        .await;
    let stranger = Uuid::new_v4();
    response_json(library.api.get(&path, Some(stranger)).await, 404).await;
}

#[tokio::test]
async fn a_late_link_between_captured_files_cannot_drop_a_remix_restriction_on_restore() {
    let storage = Rustfs::start().await;
    let (api, writer, mut plan) = start(&storage).await;
    plan["entries"][1]["permission"]["uses"]["remix"] = json!("restricted");
    let receipt = submit(&api, writer, &plan, 201).await;
    let case = open(api, writer, &receipt).await;
    let id = snapshot_export::snapshot(&case.api, case.id, writer).await;
    let output = uuid(&receipt["entries"][0]["revision_id"]);
    let source = &receipt["entries"][1]["revision_id"];
    case.put(
        &format!("revisions/{output}/inputs"),
        json!({"revision_ids":[source]}),
        200,
    )
    .await;
    let path = format!("/{}/snapshots/{id}", case.id);
    let detail = response_json(case.api.get(&path, Some(writer)).await, 200).await;
    assert_eq!(detail["restore"], "unknown");
    assert_eq!(detail["zip_export"], "unknown");
    restore(&case, id, 403).await;
}

#[tokio::test]
async fn a_later_input_annotation_does_not_silently_expand_a_snapshot_grant() {
    let storage = Rustfs::start().await;
    let (api, writer, plan) = start(&storage).await;
    let receipt = submit(&api, writer, &plan, 201).await;
    let case = open(api, writer, &receipt).await;
    let id = snapshot_export::snapshot(&case.api, case.id, writer).await;
    let later = case
        .save(upload(Uuid::new_v4(), "missing.step", b"cad", None), 201)
        .await;
    let path = format!(
        "revisions/{}/inputs",
        uuid(&receipt["entries"][1]["revision_id"])
    );
    case.put(&path, json!({"revision_ids":[later["revision_id"]]}), 200)
        .await;
    let path = format!("/{}/snapshots/{id}", case.id);
    let detail = response_json(case.api.get(&path, Some(writer)).await, 200).await;
    assert_eq!(detail["dependencies"], json!([]));
    assert_eq!(detail["zip_export"], "unknown");
    response_json(
        case.api
            .get(&format!("{path}/download"), Some(writer))
            .await,
        403,
    )
    .await;
    restore(&case, id, 403).await;
}

#[tokio::test]
async fn missing_permission_for_the_last_entry_stores_nothing() {
    let storage = Rustfs::start().await;
    let (api, writer, plan) = start(&storage).await;
    for field in ["managed_storage", "editable_copy"] {
        let mut restricted = plan.clone();
        restricted["entries"][1]["permission"]["uses"][field] = json!("restricted");
        submit(&api, writer, &restricted, 403).await;
        restricted["entries"][1]["permission"]["uses"]
            .as_object_mut()
            .unwrap()
            .remove(field);
        submit(&api, writer, &restricted, 403).await;
    }
    let mut unknown = plan.clone();
    unknown["entries"][1]["permission"]["evidence"] = Value::Null;
    submit(&api, writer, &unknown, 403).await;
    unknown["entries"][1]["permission"] = Value::Null;
    submit(&api, writer, &unknown, 403).await;
    let mut invalid = plan.clone();
    invalid["entries"][1]["attribution"]["license_url"] =
        json!("https://user:password@example.org/");
    submit(&api, writer, &invalid, 422).await;
    let mut empty = plan.clone();
    empty["entries"][1]["permission"]["evidence"]["granted_by"] = json!("   ");
    submit(&api, writer, &empty, 422).await;
    let objects = storage
        .s3
        .list_objects_v2()
        .bucket(&storage.bucket)
        .send()
        .await
        .unwrap();
    assert!(objects.contents().is_empty());
    let list = response_json(api.get("", Some(writer)).await, 200).await;
    assert_eq!(list["projects"], json!([]));
}

#[tokio::test]
async fn a_restricted_historical_parent_still_blocks_the_archive_and_restore() {
    let storage = Rustfs::start().await;
    let (api, writer, mut plan) = start(&storage).await;
    let uses = &mut plan["entries"][1]["permission"]["uses"];
    uses["zip_export"] = json!("restricted");
    uses.as_object_mut().unwrap().remove("restore");
    let receipt = submit(&api, writer, &plan, 201).await;
    let case = open(api, writer, &receipt).await;
    let parent = uuid(&receipt["entries"][1]["revision_id"]);
    case.save(
        upload(Uuid::new_v4(), "later.3mf", &fixture(), Some(parent)),
        201,
    )
    .await;
    let id = snapshot_export::snapshot(&case.api, case.id, writer).await;
    let path = format!("/{}/snapshots/{id}", case.id);
    let detail = response_json(case.api.get(&path, Some(writer)).await, 200).await;
    assert_eq!(detail["dependencies"][0]["revision_id"], parent.to_string());
    assert_eq!(
        detail["dependencies"][0]["attribution"]["user"]["creator"],
        "B"
    );
    assert_eq!(detail["zip_export"], "restricted");
    assert_eq!(detail["restore"], "unknown");
    response_json(
        case.api
            .get(&format!("{path}/download"), Some(writer))
            .await,
        403,
    )
    .await;
    restore(&case, id, 403).await;
}

#[tokio::test]
async fn a_legacy_listing_and_a_later_3mf_keep_their_own_claims() {
    let storage = Rustfs::start().await;
    let api = Api::start(storage.config()).await;
    let writer = Uuid::new_v4();
    let first = form(Uuid::new_v4(), "Project", SOURCE, fixture())
        .text("creator", "First artist")
        .text("license", "First terms");
    let imported = response_json(api.import(writer, first).await, 201).await;
    let case = Library {
        id: project_id(&imported),
        api,
        writer,
        imported,
    };
    let next = upload(
        Uuid::new_v4(),
        "other.3mf",
        &presentation::rich_fixture(),
        None,
    );
    let saved = case.save(next, 201).await;
    let reader = lineage::add_reader(&case).await;
    let history = case.files(reader).await;
    let original = &history["files"][0]["revisions"][0];
    assert_eq!(original["attribution"]["user"]["creator"], "First artist");
    assert_eq!(original["attribution"]["user"]["source_url"], SOURCE);
    assert_eq!(original["attribution"]["user"]["license"], "First terms");
    assert!(original["permissions"].is_null());
    let next = &file(&history, &saved["file_id"])["revisions"][0];
    assert_eq!(
        next["attribution"]["embedded"]["creator"],
        "Embedded designer"
    );
    assert_eq!(
        next["attribution"]["embedded"]["license"],
        "Embedded license"
    );
    assert_eq!(
        next["attribution"]["embedded"]["profile_title"],
        "Large and small"
    );
    assert_eq!(next["attribution"]["user"], json!({}));
    assert!(next["permissions"].is_null());
}

#[tokio::test]
async fn an_updated_download_keeps_its_own_listing_and_exact_older_parent() {
    let storage = Rustfs::start().await;
    let (api, writer, mut plan) = start(&storage).await;
    plan["destination"]["initial_entry_id"] = plan["entries"][1]["id"].clone();
    let receipt = submit(&api, writer, &plan, 201).await;
    let case = open(api, writer, &receipt).await;
    let root = &receipt["entries"][1];
    let parent = Some(uuid(&root["revision_id"]));
    let before = case.files(writer).await;
    let original = &file(&before, &root["file_id"])["revisions"][0];
    assert_eq!(original["permissions"]["basis"], "permission");
    assert_eq!(original["attribution"]["user"]["source_url"], SOURCE);
    let edit = upload(Uuid::new_v4(), "edit.3mf", &fixture(), parent);
    let sibling = case.save(edit, 201).await;

    let url = "https://models.example/listing?id=12#profileId-42";
    let save_id = Uuid::new_v4();
    let request = || upload(save_id, "updated.3mf", &fixture(), parent);
    let saved = case.save(request().text("source_url", url), 201).await;
    assert_eq!(saved["file_id"], root["file_id"]);
    assert_eq!(
        case.save(request().text("source_url", url), 200).await,
        saved
    );
    case.save(request().text("source_url", SOURCE), 409).await;
    case.save(request(), 409).await;

    let after = case.files(writer).await;
    let history = &file(&after, &root["file_id"])["revisions"];
    assert_eq!(history.as_array().unwrap().len(), 3);
    assert_eq!(history[0]["attribution"], original["attribution"]);
    assert_eq!(history[0]["permissions"], original["permissions"]);
    assert_eq!(history[1]["id"], sibling["revision_id"]);
    assert_eq!(history[1]["attribution"]["user"], json!({}));
    assert!(history[1]["permissions"].is_null());
    let updated = &history[2];
    assert_eq!(updated["id"], saved["revision_id"]);
    assert_eq!(updated["parent_revision_id"], root["revision_id"]);
    assert_eq!(updated["origin"], "parent");
    assert_eq!(updated["attribution"]["method"], "device");
    assert_eq!(updated["attribution"]["user"], json!({"source_url":url}));
    assert_eq!(updated["attribution"]["embedded"], json!({}));
    assert!(updated["permissions"].is_null());
    let detail = case.api.get(&format!("/{}", case.id), Some(writer)).await;
    assert_eq!(response_json(detail, 200).await, case.imported);
}

#[tokio::test]
async fn remix_is_checked_on_exact_parents_and_transitive_inputs() {
    let storage = Rustfs::start().await;
    let (api, writer, mut plan) = start(&storage).await;
    plan["entries"][1]["permission"]["uses"]["remix"] = json!("restricted");
    let receipt = submit(&api, writer, &plan, 201).await;
    let case = open(api, writer, &receipt).await;
    let parent = uuid(&receipt["entries"][1]["revision_id"]);
    case.save(
        upload(Uuid::new_v4(), "later.3mf", &fixture(), Some(parent)),
        403,
    )
    .await;
    let derived = |source| {
        upload(Uuid::new_v4(), "mesh.stl", b"mesh", None)
            .text("derivation", json!({"revision_ids":[source]}).to_string())
    };
    case.save(derived(parent), 403).await;
    let independent = case
        .save(upload(Uuid::new_v4(), "mesh.stl", b"mesh", None), 201)
        .await;
    // Recording the truth about an existing revision is not making a new remix.
    let path = format!("revisions/{}/inputs", uuid(&independent["revision_id"]));
    case.put(&path, json!({"revision_ids":[parent]}), 200).await;
    case.save(derived(uuid(&independent["revision_id"])), 403)
        .await;
    case.save(derived(uuid(&receipt["entries"][0]["revision_id"])), 201)
        .await;
    assert_eq!(
        case.files(writer).await["files"].as_array().unwrap().len(),
        4
    );
}
