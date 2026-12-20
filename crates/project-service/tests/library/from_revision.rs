use super::revisions::{Library, file, upload, uuid};
use super::*;

const SCOPE: &str = "X-Prism3D-Import-Scope";

fn permission() -> Value {
    json!({
        "basis":"permission",
        "evidence":{"granted_by":"Designer","reference":"Private destination letter"},
        "uses":{"managed_storage":"allowed","editable_copy":"allowed","remix":"allowed",
                "restore":"allowed","zip_export":"allowed"}
    })
}

fn plan(case: &Library, revision: &Value, generation: i64) -> Value {
    json!({
        "import_id": Uuid::new_v4(), "location_id":case.imported["location_id"],
        "source":{"project_id":case.id,"revision_id":revision,
                  "location_revision":case.imported["location_revision"],"generation":generation},
        "destination":{"type":"new","title":"Independent design"},
        "permission":permission()
    })
}

fn request(api: &Api, who: Uuid, input: &Value) -> reqwest::RequestBuilder {
    api.client
        .post(format!("{}/from-revision", api.endpoint))
        .header("X-Prism3D-Profile", who.to_string())
        .header("X-Prism3D-Upload", "1")
        .json(input)
}

async fn submit(api: &Api, who: Uuid, input: &Value, status: u16) -> Value {
    let reply = request(api, who, input)
        .header(SCOPE, who.to_string())
        .send()
        .await
        .unwrap();
    response_json(reply, status).await
}

async fn reviewed(storage: &Rustfs) -> Library {
    let case = Library::start(storage).await;
    let revision = uuid(&case.imported["revision_id"]);
    assert_eq!(
        rights::declare(&case, revision, &permission())
            .await
            .status(),
        204
    );
    case
}

async fn history(case: &Library, project: Uuid) -> Value {
    response_json(
        case.api
            .get(&format!("/{project}/files"), Some(case.writer))
            .await,
        200,
    )
    .await
}

async fn listed_copy(case: &Library, receipt: &Value) -> Uuid {
    let list = response_json(case.api.get("", Some(case.writer)).await, 200).await;
    let projects = list["projects"].as_array().unwrap();
    assert_eq!(projects.len(), 2);
    let id = projects
        .iter()
        .map(project_id)
        .find(|id| *id != case.id)
        .expect("new Library project");
    assert_eq!(receipt["project_id"], json!(id));
    id
}

#[tokio::test]
async fn following_an_origin_needs_read_access_to_both_projects_not_a_remix_grant() {
    let storage = Rustfs::start().await;
    let case = reviewed(&storage).await;
    let input = plan(&case, &case.imported["revision_id"], 1);
    let receipt = submit(&case.api, case.writer, &input, 201).await;
    let target = listed_copy(&case, &receipt).await;
    let path = format!("/{target}/files");
    let reader = lineage::add_reader(&case).await;
    response_json(case.api.get(&path, Some(reader)).await, 404).await;
    sqlx::query("insert into project_members (project_id,profile_id,access) values ($1,$2,'read')")
        .bind(target)
        .bind(reader)
        .execute(case.api.pool())
        .await
        .unwrap();
    let files = response_json(case.api.get(&path, Some(reader)).await, 200).await;
    let link = &files["files"][0]["revisions"][0]["source_revision"];
    assert_eq!(link["project_id"], json!(case.id));
    let source = case.files(reader).await;
    assert_eq!(
        link["revision_id"],
        source["files"][0]["revisions"][0]["id"]
    );
    submit(&case.api, reader, &input, 404).await;
    sqlx::query("delete from project_members where project_id=$1 and profile_id=$2")
        .bind(case.id)
        .bind(reader)
        .execute(case.api.pool())
        .await
        .unwrap();
    let after = response_json(case.api.get(&path, Some(reader)).await, 200).await;
    assert!(
        after["files"][0]["revisions"][0]
            .get("source_revision")
            .is_none()
    );
}

#[tokio::test]
async fn a_project_starts_with_the_exact_older_original_and_an_access_checked_origin() {
    let storage = Rustfs::start().await;
    let case = reviewed(&storage).await;
    let source = &case.imported["revision_id"];
    let sibling = upload(
        Uuid::new_v4(),
        "later.3mf",
        &presentation::rich_fixture(),
        Some(uuid(source)),
    );
    case.save(sibling, 201).await;
    let before = case.files(case.writer).await;
    let input = plan(&case, source, 2);
    let receipt = submit(&case.api, case.writer, &input, 201).await;
    let project = listed_copy(&case, &receipt).await;
    let result = &receipt["entries"][0];
    assert_ne!(project, case.id);
    let detail = response_json(
        case.api
            .get(&format!("/{project}"), Some(case.writer))
            .await,
        200,
    )
    .await;
    assert_eq!(detail["title"], "Independent design");
    assert_eq!(detail["source_url"], SOURCE);
    assert_eq!(detail["file_count"], 1);
    assert_eq!(detail["revision_id"], result["revision_id"]);
    assert_eq!(detail["file_id"], result["file_id"]);
    originals::assert_bytes(&case.api, case.writer, &detail, &fixture()).await;
    let saved = history(&case, project).await;
    assert_eq!(saved["models"][0]["id"], result["model_id"]);
    let first = &saved["files"][0]["revisions"][0];
    assert_eq!(first["origin"], "revision");
    assert_eq!(
        first["source_revision"],
        json!({"project_id":case.id,"revision_id":source})
    );
    assert!(first["parent_revision_id"].is_null() && first["derivation"].is_null());
    assert_eq!(first["attribution"]["method"], "revision");
    assert_eq!(first["attribution"]["user"]["source_url"], SOURCE);
    assert_eq!(case.files(case.writer).await, before);
    assert_eq!(case.api.queue(case.writer).await["items"], json!([]));

    sqlx::query("delete from project_members where project_id=$1")
        .bind(case.id)
        .execute(case.api.pool())
        .await
        .unwrap();
    let redacted = history(&case, project).await;
    assert!(!redacted.to_string().contains(&case.id.to_string()));
    assert!(!redacted.to_string().contains(source.as_str().unwrap()));
    assert_eq!(
        redacted["files"][0]["revisions"][0]["attribution"],
        first["attribution"]
    );
    originals::assert_bytes(&case.api, case.writer, &detail, &fixture()).await;
    response_json(
        originals::download(&case.api, case.writer, &case.imported).await,
        404,
    )
    .await;
}

#[tokio::test]
async fn concurrent_model_starts_share_one_receipt_without_changing_the_original_model() {
    let storage = Rustfs::start().await;
    let case = reviewed(&storage).await;
    let before = case.files(case.writer).await;
    let mut input = plan(&case, &case.imported["revision_id"], 1);
    input["destination"] = json!({"type":"new_model","name":"Variant","project_id":case.id,
        "location_revision":case.imported["location_revision"],"generation":1});
    let post = || {
        request(&case.api, case.writer, &input)
            .header(SCOPE, case.writer.to_string())
            .send()
    };
    let (a, b) = tokio::join!(post(), post());
    let (a, b) = (a.unwrap(), b.unwrap());
    let (new, retry) = if a.status() == 201 { (a, b) } else { (b, a) };
    let receipt = response_json(new, 201).await;
    assert_eq!(response_json(retry, 200).await, receipt);
    assert_eq!(uuid(&receipt["project_id"]), case.id);
    let entry = &receipt["entries"][0];
    let after = case.files(case.writer).await;
    assert_eq!(after["generation"], 2);
    assert_eq!(after["models"].as_array().unwrap().len(), 2);
    assert_eq!(
        after["models"][1],
        json!({"id":entry["model_id"],"name":"Variant"})
    );
    assert_eq!(file(&after, &before["files"][0]["id"]), &before["files"][0]);
    let new_file = file(&after, &entry["file_id"]);
    assert_eq!(new_file["model_id"], entry["model_id"]);
    assert_eq!(new_file["revisions"][0]["id"], entry["revision_id"]);
    assert!(new_file["revisions"][0]["parent_revision_id"].is_null());
    let path = format!("/receipts/{}", uuid(&input["import_id"]));
    assert_eq!(
        response_json(case.api.get(&path, Some(case.writer)).await, 200).await,
        receipt
    );
    response_json(case.api.get(&path, Some(Uuid::new_v4())).await, 404).await;
    input["destination"]["name"] = json!("Changed");
    submit(&case.api, case.writer, &input, 409).await;
    input["import_id"] = json!(Uuid::new_v4());
    submit(&case.api, case.writer, &input, 409).await;
    assert_eq!(case.files(case.writer).await, after);
}

#[tokio::test]
async fn source_and_destination_reviews_are_independent_and_fail_closed() {
    let storage = Rustfs::start().await;
    let case = Library::start(&storage).await;
    let input = plan(&case, &case.imported["revision_id"], 1);
    let unscoped = request(&case.api, case.writer, &input)
        .send()
        .await
        .unwrap();
    response_json(unscoped, 412).await;
    submit(&case.api, Uuid::new_v4(), &input, 404).await;
    submit(&case.api, case.writer, &input, 403).await;
    let mut grant = permission();
    grant["uses"]["remix"] = json!("restricted");
    let source = uuid(&case.imported["revision_id"]);
    assert_eq!(rights::declare(&case, source, &grant).await.status(), 204);
    submit(&case.api, case.writer, &input, 403).await;
    let mut missing = input.clone();
    missing["source"]["revision_id"] = json!(Uuid::new_v4());
    submit(&case.api, case.writer, &missing, 404).await;
    let reader = lineage::add_reader(&case).await;
    submit(&case.api, reader, &input, 404).await;
    let path = format!("/receipts/{}", uuid(&input["import_id"]));
    response_json(case.api.get(&path, Some(case.writer)).await, 404).await;
    let list = response_json(case.api.get("", Some(case.writer)).await, 200).await;
    assert_eq!(list["projects"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn a_cross_location_copy_does_not_read_from_the_old_bucket_after_publication() {
    let storage = Rustfs::start().await;
    let location = moves::LibraryMove::start(&storage, &storage.server.endpoint).await;
    let case = Library {
        writer: location.writer,
        id: project_id(&location.project),
        imported: location.project,
        api: location.api,
    };
    let source = &case.imported["revision_id"];
    assert_eq!(
        rights::declare(&case, uuid(source), &permission())
            .await
            .status(),
        204
    );
    let mut input = plan(&case, source, 1);
    input["location_id"] = location.archive.clone();
    let mut invalid = input.clone();
    invalid["permission"]["uses"]["editable_copy"] = json!("restricted");
    submit(&case.api, case.writer, &invalid, 403).await;
    invalid = input.clone();
    invalid["source"]["location_revision"] = json!(Uuid::new_v4());
    submit(&case.api, case.writer, &invalid, 409).await;
    let receipt = submit(&case.api, case.writer, &input, 201).await;
    let id = listed_copy(&case, &receipt).await;
    let detail = response_json(
        case.api.get(&format!("/{id}"), Some(case.writer)).await,
        200,
    )
    .await;
    assert_eq!(detail["location_id"], location.archive);
    overwrite_blob(
        &storage,
        &blob_key(&fixture()),
        ByteStream::from_static(b"corrupt"),
    )
    .await;
    moves::corrupt_model(&storage).await;
    originals::assert_bytes(&case.api, case.writer, &detail, &fixture()).await;
    let path = format!("/{id}/revisions/{}/download", uuid(&detail["revision_id"]));
    assert_eq!(case.api.get(&path, Some(case.writer)).await.status(), 200);
    assert_eq!(submit(&case.api, case.writer, &input, 200).await, receipt);
    input["import_id"] = json!(Uuid::new_v4());
    submit(&case.api, case.writer, &input, 503).await;
}

#[tokio::test]
async fn a_new_history_preserves_credit_and_does_not_upgrade_input_rights() {
    let storage = Rustfs::start().await;
    let api = Api::start(storage.config()).await;
    let writer = Uuid::new_v4();
    let mut group = rights::selection(local::location(&api, writer).await);
    group["entries"][1]["permission"]["uses"]["zip_export"] = json!("restricted");
    group["entries"][1]["permission"]["uses"]
        .as_object_mut()
        .unwrap()
        .remove("restore");
    let saved = rights::submit(&api, writer, &group, 201).await;
    let case = rights::open(api, writer, &saved).await;
    let output = &saved["entries"][0]["revision_id"];
    let input = &saved["entries"][1]["revision_id"];
    case.put(
        &format!("revisions/{}/inputs", uuid(output)),
        json!({"revision_ids":[input]}),
        200,
    )
    .await;
    let mut copy = plan(&case, output, 2);
    let result = submit(&case.api, writer, &copy, 201).await;
    let id = listed_copy(&case, &result).await;
    let current = history(&case, id).await;
    let revision = &current["files"][0]["revisions"][0];
    assert_eq!(revision["attribution"]["user"]["creator"], "A");
    assert!(
        revision["attribution"]["source_credits"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["user"]["profile_author"] == "C")
    );
    assert_eq!(revision["permissions"]["uses"]["zip_export"], "restricted");
    assert!(revision["permissions"]["uses"]["restore"].is_null());
    assert!(!current.to_string().contains("Private"));
    let snapshot = snapshot_export::snapshot(&case.api, id, writer).await;
    let path = format!("/{id}/snapshots/{snapshot}/download");
    response_json(case.api.get(&path, Some(writer)).await, 403).await;
    // Replaying the recorded inputs is safe, but adding an input to a
    // dependency would change the credit and permissions of the copy.
    case.put(
        &format!("revisions/{}/inputs", uuid(output)),
        json!({"revision_ids":[input]}),
        200,
    )
    .await;
    let extra = case
        .save(upload(Uuid::new_v4(), "extra.step", b"extra", None), 201)
        .await;
    case.put(
        &format!("revisions/{}/inputs", uuid(input)),
        json!({"revision_ids":[extra["revision_id"]]}),
        409,
    )
    .await;
    copy["permission"]["evidence"]["reference"] = json!("different letter");
    submit(&case.api, writer, &copy, 409).await;
}

#[tokio::test]
async fn copied_history_rejects_late_inputs_on_the_source_and_its_edit_parent() {
    let storage = Rustfs::start().await;
    let api = Api::start(storage.config()).await;
    let writer = Uuid::new_v4();
    let mut group = rights::selection(local::location(&api, writer).await);
    group["entries"][1]["permission"]["uses"]["zip_export"] = json!("restricted");
    let saved = rights::submit(&api, writer, &group, 201).await;
    let case = rights::open(api, writer, &saved).await;
    let parent = uuid(&saved["entries"][0]["revision_id"]);
    let edit = case
        .save(
            upload(Uuid::new_v4(), "part.step", b"edit", Some(parent)),
            201,
        )
        .await;
    let child = uuid(&edit["revision_id"]);
    assert_eq!(
        rights::declare(&case, child, &permission()).await.status(),
        204
    );
    let copy = plan(&case, &edit["revision_id"], 2);
    submit(&case.api, writer, &copy, 201).await;
    let before = case.files(writer).await;
    let late = json!({"revision_ids":[saved["entries"][1]["revision_id"]]});
    for revision in [parent, child] {
        case.put(&format!("revisions/{revision}/inputs"), late.clone(), 409)
            .await;
    }
    assert_eq!(case.files(writer).await, before);
    let next = case
        .save(upload(Uuid::new_v4(), "new.step", b"new", Some(child)), 201)
        .await;
    let path = format!("revisions/{}/inputs", uuid(&next["revision_id"]));
    case.put(&path, late, 200).await;
}

#[tokio::test]
async fn copying_a_copy_keeps_the_step_original_and_flat_credit_without_widening_rights() {
    let storage = Rustfs::start().await;
    let api = Api::start(storage.config()).await;
    let writer = Uuid::new_v4();
    let group = rights::selection(local::location(&api, writer).await);
    let saved = rights::submit(&api, writer, &group, 201).await;
    let case = rights::open(api, writer, &saved).await;
    let mut first = plan(&case, &case.imported["revision_id"], 1);
    first["permission"] = group["entries"][0]["permission"].clone();
    first["permission"]["uses"]["zip_export"] = json!("restricted");
    let receipt = submit(&case.api, writer, &first, 201).await;
    let next = rights::open(case.api, writer, &receipt).await;
    let mut second = plan(&next, &next.imported["revision_id"], 1);
    second["permission"] = group["entries"][0]["permission"].clone();
    let result = submit(&next.api, writer, &second, 201).await;
    let last = rights::open(next.api, writer, &result).await;
    let files = last.files(writer).await;
    let revision = &files["files"][0]["revisions"][0];
    let credits = revision["attribution"]["source_credits"]
        .as_array()
        .unwrap();
    assert_eq!(credits.len(), 2);
    assert!(credits.iter().all(|c| c.get("source_credits").is_none()));
    assert!(
        credits
            .iter()
            .any(|c| c["method"] == "device" && c["user"]["creator"] == "A")
    );
    assert_eq!(
        revision["source_revision"]["revision_id"],
        second["source"]["revision_id"]
    );
    assert_eq!(revision["permissions"]["uses"]["zip_export"], "restricted");
    let original = originals::download(&last.api, writer, &last.imported).await;
    assert_eq!(original.status(), 200);
    assert_eq!(original.bytes().await.unwrap(), &b"CAD"[..]);
}

#[tokio::test]
async fn a_new_model_in_another_project_keeps_its_credit_after_export_and_restore() {
    let storage = Rustfs::start().await;
    let api = Api::start(storage.config()).await;
    let writer = Uuid::new_v4();
    let location = local::location(&api, writer).await;
    let source = rights::submit(&api, writer, &rights::selection(location), 201).await;
    let case = rights::open(api, writer, &source).await;
    let from = &source["entries"][1]["revision_id"];
    let mut copy = plan(&case, from, 1);
    let first = submit(&case.api, writer, &copy, 201).await;
    let target = listed_copy(&case, &first).await;
    let detail = response_json(case.api.get(&format!("/{target}"), Some(writer)).await, 200).await;
    assert_eq!(detail["creator"], "B");
    assert_eq!(detail["license"], "Permission by letter");
    assert_eq!(detail["details"]["profile_title"], "Large and small");
    copy["import_id"] = json!(Uuid::new_v4());
    copy["destination"] = json!({"type":"new_model","project_id":target,"name":"Second",
        "generation":1,"location_revision":detail["location_revision"]});
    let next = submit(&case.api, writer, &copy, 201).await;
    let after = history(&case, target).await;
    assert_eq!(after["files"].as_array().unwrap().len(), 2);
    let new_file = file(&after, &next["entries"][0]["file_id"]);
    let revision = &new_file["revisions"][0];
    assert_eq!(revision["source_revision"]["revision_id"], *from);
    assert_eq!(revision["attribution"]["user"]["profile_author"], "C");
    assert_eq!(
        revision["attribution"]["embedded"]["creator"],
        "Embedded designer"
    );
    assert!(!after.to_string().contains("Private"));
    let snapshot = snapshot_export::snapshot(&case.api, target, writer).await;
    let path = format!("/{target}/snapshots/{snapshot}");
    let (manifest, _) = snapshot_export::unpack(
        case.api
            .get(&format!("{path}/download"), Some(writer))
            .await,
    )
    .await;
    assert!(!manifest.to_string().contains(from.as_str().unwrap()));
    assert!(!manifest.to_string().contains("Private"));
    assert_eq!(
        file(&manifest, &new_file["id"])["attribution"],
        revision["attribution"]
    );
    let restored = case
        .api
        .project_request(
            reqwest::Method::POST,
            target,
            &format!("snapshots/{snapshot}/restore"),
        )
        .header("X-Prism3D-Profile", writer.to_string())
        .json(&json!({
            "request_id": Uuid::new_v4(),
            "location_revision": detail["location_revision"],
            "title": "Restored"
        }))
        .send()
        .await
        .unwrap();
    let restored = response_json(restored, 201).await;
    let history = history(&case, uuid(&restored["project_id"])).await;
    assert_eq!(
        history["files"][0]["revisions"][0]["source_revision"]["revision_id"],
        *from
    );
}

#[tokio::test]
async fn a_legacy_package_is_not_rebuilt_or_claimed_as_an_original() {
    let storage = Rustfs::start().await;
    let case = reviewed(&storage).await;
    let mut input = plan(&case, &case.imported["revision_id"], 1);
    input["permission"]["basis"] = json!("own_design");
    submit(&case.api, case.writer, &input, 403).await;
    input["permission"] = permission();
    sqlx::query("update project_file_revisions set original=null")
        .execute(case.api.pool())
        .await
        .unwrap();
    submit(&case.api, case.writer, &input, 422).await;
    let path = format!("/receipts/{}", uuid(&input["import_id"]));
    response_json(case.api.get(&path, Some(case.writer)).await, 404).await;
}

#[tokio::test]
async fn a_changed_audience_while_reading_the_original_cannot_publish_a_copy() {
    let storage = Rustfs::start().await;
    let key = blob_key(&fixture());
    let (relay, task, reading, resume) =
        settings::gated_relay(storage.server.endpoint.clone(), move |request| {
            request.method() == reqwest::Method::GET && request.uri().path().ends_with(&key)
        })
        .await;
    let api = Api::start(storage.config_at(&relay)).await;
    let writer = Uuid::new_v4();
    let imported = response_json(
        api.import(writer, form(Uuid::new_v4(), "Source", SOURCE, fixture()))
            .await,
        201,
    )
    .await;
    let case = Library {
        id: project_id(&imported),
        api,
        writer,
        imported,
    };
    let source = &case.imported["revision_id"];
    assert_eq!(
        rights::declare(&case, uuid(source), &permission())
            .await
            .status(),
        204
    );
    let input = plan(&case, source, 1);
    tokio::join!(submit(&case.api, writer, &input, 409), async {
        tokio::time::timeout(Duration::from_secs(10), reading.notified())
            .await
            .unwrap();
        lineage::add_reader(&case).await;
        resume.notify_one();
    });
    let path = format!("/receipts/{}", uuid(&input["import_id"]));
    response_json(case.api.get(&path, Some(writer)).await, 404).await;
    let list = response_json(case.api.get("", Some(writer)).await, 200).await;
    assert_eq!(list["projects"].as_array().unwrap().len(), 1);
    task.abort();
}
