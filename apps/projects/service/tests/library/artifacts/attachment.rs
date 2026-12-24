use super::*;
use revisions::{Library, file};

fn intent(project: &Value, artifact: &Value) -> Value {
    json!({
        "import_id": Uuid::new_v4(), "artifact_id": artifact["id"],
        "project_id": project["id"], "location_id": project["location_id"],
        "location_revision": project["location_revision"], "generation": 1
    })
}

async fn stage(api: &Api, profile: Uuid, project: &Value, name: &str, bytes: &[u8]) -> Value {
    let form = selection(Uuid::new_v4(), uuid(&project["location_id"]), name, bytes);
    response_json(send(api, profile, form).await, 201).await
}

async fn attach(api: &Api, writer: Uuid, plan: &Value) -> Response {
    api.client
        .post(format!("{}/from-artifact", api.endpoint))
        .header("X-Prism3D-Profile", writer.to_string())
        .header("X-Prism3D-Import-Scope", writer.to_string())
        .header("X-Prism3D-Upload", "1")
        .json(plan)
        .send()
        .await
        .unwrap()
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[tokio::test]
async fn a_managed_artifact_copies_its_exact_original_to_another_location() {
    let f = managed_s3::Fixture::start().await;
    let api = &f.api;
    let original = local::upload(Uuid::new_v4(), f.local, FILE_NAME, &fixture());
    let project = response_json(local::send(api, f.writer, original).await, 201).await;
    let artifact = selection(Uuid::new_v4(), f.location, NAME, TOOLPATH);
    let source = response_json(send(api, f.writer, artifact).await, 201).await;
    let plan = intent(&project, &source);
    let copied = response_json(attach(api, f.writer, &plan).await, 201).await;
    let revision = uuid(&copied["entries"][0]["revision_id"]);
    let original = format!("/{}/revisions/{revision}/original", project_id(&project));
    let response = api.get(&original, Some(f.writer)).await;
    assert_eq!(response.status(), 200);
    assert_eq!(response.bytes().await.unwrap().as_ref(), TOOLPATH);
    assert_eq!(
        response_json(attach(api, f.writer, &plan).await, 200).await,
        copied
    );
}

#[tokio::test]
async fn discard_preview_checks_ownership_holds_pins_and_attached_copies() {
    use project_service::accounting::{Blocker, Error, Removal, preview};
    use project_service::retention::{Change, Reference, Target};

    let storage = Rustfs::start().await;
    let case = Library::start(&storage).await;
    let api = &case.api;
    let source = stage(api, case.writer, &case.imported, NAME, TOOLPATH).await;
    let id = uuid(&source["id"]);
    let inspect = || preview(api.pool(), case.writer, Removal::Artifact(id));
    assert_eq!(
        removal::impact(inspect().await.unwrap()),
        (0, TOOLPATH.len() as u64)
    );
    let other = Uuid::new_v4();
    stage(api, other, &case.imported, NAME, TOOLPATH).await;
    assert_eq!(
        removal::impact(inspect().await.unwrap()),
        (TOOLPATH.len() as u64, 0)
    );
    assert!(matches!(
        preview(api.pool(), other, Removal::Artifact(id)).await,
        Err(Error::NotFound)
    ));
    let hold = Reference {
        id: Uuid::new_v4(),
        profile: case.writer,
        target: Target::Artifact(id),
    };
    hold.acquire(api.pool()).await.unwrap();
    removal::blocked(inspect().await.unwrap(), &[Blocker::Production]);
    hold.apply(api.pool(), Change::Cancel).await.unwrap();
    let plan = intent(&case.imported, &source);
    response_json(attach(api, case.writer, &plan).await, 201).await;
    removal::blocked(inspect().await.unwrap(), &[Blocker::Attachment]);
    protection::pin(api, case.writer, id, json!({"pinned":true}), 200).await;
    hold.apply(api.pool(), Change::PrintRecorded).await.unwrap();
    removal::blocked(
        inspect().await.unwrap(),
        &[Blocker::Attachment, Blocker::Pinned, Blocker::RecordedPrint],
    );
    check_original(api, case.writer, &source, TOOLPATH).await;
}

#[tokio::test]
async fn numbered_revision_holds_use_only_the_exact_attachments_inspected_plates() {
    use project_service::retention::{Change, Error, Reference, State, Target};

    let storage = Rustfs::start().await;
    let case = Library::start(&storage).await;
    let api = &case.api;
    let bytes = package(&[("Metadata/plate_3.gcode", TOOLPATH)]);
    let source = stage(api, case.writer, &case.imported, FILE_NAME, &bytes).await;
    let plan = intent(&case.imported, &source);
    let saved = response_json(attach(api, case.writer, &plan).await, 201).await;
    let revision = uuid(&saved["entries"][0]["revision_id"]);
    let reference = |revision, number| Reference {
        id: Uuid::new_v4(),
        profile: case.writer,
        target: Target::RevisionPlate {
            project: case.id,
            revision,
            number,
        },
    };
    let pool = api.pool();
    let inspected = reference(revision, 3);
    assert_eq!(inspected.acquire(pool).await.unwrap(), State::Pending);
    assert!(matches!(
        reference(revision, 1).acquire(pool).await,
        Err(Error::Unavailable)
    ));
    let whole = Reference {
        target: Target::Revision {
            project: case.id,
            revision,
        },
        ..inspected
    };
    assert!(matches!(
        whole.apply(pool, Change::Cancel).await,
        Err(Error::Unavailable)
    ));
    // An edit can share the same filename, file kind and bytes without having
    // gone through artifact inspection. Do not inherit the parent's plate list.
    let edit = revisions::upload(Uuid::new_v4(), FILE_NAME, &bytes, Some(revision));
    let child = case.save(edit, 201).await;
    let uninspected = reference(uuid(&child["revision_id"]), 3);
    assert!(matches!(
        uninspected.acquire(pool).await,
        Err(Error::Unavailable)
    ));
    assert_eq!(
        inspected.apply(pool, Change::Start).await.unwrap(),
        State::Live
    );
}

#[tokio::test]
async fn a_confirmed_plate_starts_one_sliced_history_with_private_provenance() {
    let storage = Rustfs::start().await;
    let case = Library::start(&storage).await;
    let writer = case.writer;
    let api = &case.api;
    let bytes = package(&[("Metadata/plate_3.gcode", TOOLPATH)]);
    let source = stage(api, writer, &case.imported, FILE_NAME, &bytes).await;
    let mut plan = intent(&case.imported, &source);
    plan["model_id"] = case.files(writer).await["models"][0]["id"].clone();
    let (a, b) = tokio::join!(attach(api, writer, &plan), attach(api, writer, &plan));
    let (created, retry) = if a.status() == 201 { (a, b) } else { (b, a) };
    let saved = response_json(created, 201).await;
    assert_eq!(response_json(retry, 200).await, saved);
    let status = get(api, writer, uuid(&source["id"]), "/pin").await;
    assert_eq!(
        response_json(status, 200).await,
        json!({"pinned":false,"protected":true})
    );
    let id = uuid(&source["id"]);
    assert_eq!(
        lifecycle::retention(api, writer, id).await["reasons"],
        json!(["library"])
    );
    lifecycle::discard(api, writer, id, true, 409).await;
    let path = format!("/receipts/{}", uuid(&plan["import_id"]));
    assert_eq!(
        response_json(api.get(&path, Some(writer)).await, 200).await,
        saved
    );
    let entry = &saved["entries"][0];
    let history = case.files(writer).await;
    assert_eq!(history["generation"], 2);
    assert_eq!(history["files"].as_array().unwrap().len(), 2);
    let attached = file(&history, &entry["file_id"]);
    assert_eq!(attached["kind"], "sliced");
    assert_eq!(attached["model_id"], plan["model_id"]);
    let root = &attached["revisions"][0];
    assert_eq!(root["origin"], "local_upload");
    assert_eq!(root["source_artifact_id"], source["id"]);
    assert_eq!(root["sha256"], source["original"]["sha256"]);
    assert_eq!(root["attribution"]["method"], "device");
    assert_eq!(root["attribution"]["slice"]["plates"], source["plates"]);
    assert!(root["parent_revision_id"].is_null());
    check_project_copy(&case, entry, &bytes, uuid(&source["id"])).await;
    check_original(api, writer, &source, &bytes).await;
}

async fn check_project_copy(case: &Library, entry: &Value, bytes: &[u8], source: Uuid) {
    let api = &case.api;
    let writer = case.writer;
    let original = format!(
        "/{}/revisions/{}/original",
        case.id,
        uuid(&entry["revision_id"])
    );
    assert_eq!(
        api.get(&original, Some(writer))
            .await
            .bytes()
            .await
            .unwrap(),
        bytes
    );
    let manifest = response_json(
        api.get(&format!("/{}/project.json", case.id), Some(writer))
            .await,
        200,
    )
    .await;
    let path = file(&manifest, &entry["file_id"])["path"].as_str().unwrap();
    assert_eq!(folder_and_extension(path).0, "Sliced");
    assert!(!manifest.to_string().contains(&source.to_string())); // allow-text-assert: the source artifact id is private
    let reader = lineage::add_reader(case).await;
    assert!(
        !case
            .files(reader)
            .await
            .to_string()
            .contains(&source.to_string())
    );
    response_json(get(api, reader, source, "/original").await, 404).await;
}

#[tokio::test]
async fn intent_and_access_are_not_inferred_from_identical_bytes() {
    let storage = Rustfs::start().await;
    let case = Library::start(&storage).await;
    let api = &case.api;
    let writer = case.writer;
    let mine = stage(api, writer, &case.imported, NAME, TOOLPATH).await;
    let other = Uuid::new_v4();
    let theirs = stage(api, other, &case.imported, NAME, TOOLPATH).await;
    let foreign = intent(&case.imported, &theirs);
    response_json(attach(api, writer, &foreign).await, 404).await;
    response_json(attach(api, other, &foreign).await, 404).await;
    let plan = intent(&case.imported, &mine);
    let spare = stage(api, writer, &case.imported, NAME, TOOLPATH).await;
    lifecycle::discard(api, writer, uuid(&spare["id"]), true, 200).await;
    let refused = intent(&case.imported, &spare);
    response_json(attach(api, writer, &refused).await, 409).await;
    for (key, value, status) in [
        ("generation", json!(2), 409),
        ("location_revision", json!(Uuid::new_v4()), 409),
        ("location_id", json!(Uuid::new_v4()), 409),
        ("model_id", json!(Uuid::new_v4()), 404),
        ("object_key", json!("unsafe"), 422),
        (
            "parent_revision_id",
            case.imported["revision_id"].clone(),
            422,
        ),
    ] {
        let mut changed = plan.clone();
        changed[key] = value;
        response_json(attach(api, writer, &changed).await, status).await;
    }
    assert_eq!(case.files(writer).await["generation"], 1);
    response_json(attach(api, writer, &plan).await, 201).await;
    let another = stage(api, writer, &case.imported, NAME, TOOLPATH).await;
    let mut changed = plan.clone();
    changed["artifact_id"] = another["id"].clone();
    response_json(attach(api, writer, &changed).await, 409).await;
    owner_sql!(
        api.pool(),
        sqlx::query("update project_members set access='read' where project_id=$1").bind(case.id),
        execute
    )
    .unwrap();
    response_json(attach(api, writer, &plan).await, 404).await;
}

#[tokio::test]
async fn discarding_an_artifact_during_its_copy_prevents_attachment_until_recovered() {
    let storage = Rustfs::start().await;
    let key = blob_key(TOOLPATH);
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
    let source = stage(&api, writer, &imported, NAME, TOOLPATH).await;
    let id = uuid(&source["id"]);
    let plan = intent(&imported, &source);
    let (response, ()) = tokio::join!(attach(&api, writer, &plan), async {
        tokio::time::timeout(Duration::from_secs(10), reading.notified())
            .await
            .unwrap();
        lifecycle::discard(&api, writer, id, true, 200).await;
        resume.notify_one();
    });
    assert_eq!(response.status(), 409);
    let files = format!("/{}/files", project_id(&imported));
    let history = response_json(api.get(&files, Some(writer)).await, 200).await;
    assert_eq!(history["generation"], 1);

    lifecycle::discard(&api, writer, id, false, 200).await;
    let saved = response_json(attach(&api, writer, &plan).await, 201).await;
    let revision = uuid(&saved["entries"][0]["revision_id"]);
    let original = format!("/{}/revisions/{revision}/original", project_id(&imported));
    assert_eq!(
        api.get(&original, Some(writer))
            .await
            .bytes()
            .await
            .unwrap()
            .as_ref(),
        TOOLPATH
    );
    task.abort();
}

#[tokio::test]
async fn binary_attachment_keeps_the_original_not_the_decoded_toolpath() {
    let storage = Rustfs::start().await;
    let case = Library::start(&storage).await;
    let writer = case.writer;
    let api = &case.api;
    let bytes = hex::decode(include_str!("cube.hex").lines().collect::<String>()).unwrap();
    let source = stage(api, writer, &case.imported, "part.bgcode", &bytes).await;
    let plan = intent(&case.imported, &source);
    let saved = response_json(attach(api, writer, &plan).await, 201).await;
    let entry = &saved["entries"][0];
    let history = case.files(writer).await;
    let revision = &file(&history, &entry["file_id"])["revisions"][0];
    assert_eq!(revision["source_artifact_id"], source["id"]);
    assert_eq!(revision["attribution"]["slice"]["kind"], "bgcode");
    let path = format!(
        "/{}/revisions/{}/original",
        case.id,
        uuid(&entry["revision_id"])
    );
    assert_eq!(
        api.get(&path, Some(writer)).await.bytes().await.unwrap(),
        bytes
    );
}

#[tokio::test]
async fn a_copy_between_locations_survives_source_damage_and_snapshot_restore() {
    let storage = Rustfs::start().await;
    let case = moves::LibraryMove::start(&storage, &storage.server.endpoint).await;
    let api = &case.api;
    let writer = case.writer;
    let source = stage(api, writer, &case.project, NAME, TOOLPATH).await;
    let moved = case
        .move_to(writer, &case.project, &case.archive, 200)
        .await;
    let project = project_id(&case.project);
    let files = format!("/{project}/files");
    let history = response_json(api.get(&files, Some(writer)).await, 200).await;
    let mut plan = intent(&moved, &source);
    plan["generation"] = history["generation"].clone();
    let saved = response_json(attach(api, writer, &plan).await, 201).await;
    overwrite_blob(
        &storage,
        &blob_key(TOOLPATH),
        ByteStream::from_static(b"damaged"),
    )
    .await;
    assert_eq!(
        response_json(attach(api, writer, &plan).await, 200).await,
        saved
    );
    let mut again = intent(&moved, &source);
    again["generation"] =
        response_json(api.get(&files, Some(writer)).await, 200).await["generation"].clone();
    response_json(attach(api, writer, &again).await, 503).await;
    let snapshot = snapshot_export::snapshot(api, project, writer).await;
    let path = format!("/{project}/snapshots/{snapshot}/download");
    let (manifest, mut zip) = snapshot_export::unpack(api.get(&path, Some(writer)).await).await;
    assert!(
        !manifest
            .to_string()
            .contains(source["id"].as_str().unwrap())
    );
    let entry = file(&manifest, &saved["entries"][0]["file_id"]);
    let path = entry["path"].as_str().unwrap();
    assert_eq!(folder_and_extension(path), ("Sliced", "gcode"));
    let mut data = Vec::new();
    zip.by_name(path).unwrap().read_to_end(&mut data).unwrap();
    assert_eq!(data, TOOLPATH);
    check_restored_source(api, writer, &moved, snapshot, &source).await;
}

async fn check_restored_source(
    api: &Api,
    writer: Uuid,
    moved: &Value,
    snapshot: Uuid,
    source: &Value,
) {
    let project = project_id(moved);
    let response = api
        .project_request(
            reqwest::Method::POST,
            project,
            &format!("snapshots/{snapshot}/restore"),
        )
        .header("X-Prism3D-Profile", writer.to_string())
        .json(&json!({
            "request_id": Uuid::new_v4(), "location_revision": moved["location_revision"],
            "title": "Restored"
        }))
        .send()
        .await
        .unwrap();
    let restored = uuid(&response_json(response, 201).await["project_id"]);
    let copy = response_json(
        api.get(&format!("/{restored}/files"), Some(writer)).await,
        200,
    )
    .await;
    assert!(
        copy["files"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["revisions"][0]["source_artifact_id"] == source["id"])
    );
}

#[tokio::test]
async fn sharing_the_project_during_download_cancels_the_copy() {
    let storage = Rustfs::start().await;
    let key = blob_key(TOOLPATH);
    let (relay, task, reading, resume) =
        settings::gated_relay(storage.server.endpoint.clone(), move |request| {
            request.method() == reqwest::Method::GET && request.uri().path().ends_with(&key)
        })
        .await;
    let case = moves::LibraryMove::start(&storage, &relay).await;
    let api = &case.api;
    let writer = case.writer;
    let source = stage(api, writer, &case.project, NAME, TOOLPATH).await;
    let plan = intent(&case.project, &source);
    let (response, ()) =
        tokio::join!(attach(api, writer, &plan), async {
            tokio::time::timeout(Duration::from_secs(10), reading.notified())
                .await
                .unwrap();
            owner_sql!(api.pool(), sqlx::query(
            "insert into project_members(project_id,profile_id,access) values ($1,$2,'read')",
        ).bind(project_id(&case.project)).bind(Uuid::new_v4()), execute)
            .unwrap();
            resume.notify_one();
        });
    response_json(response, 409).await;
    let path = format!("/receipts/{}", uuid(&plan["import_id"]));
    response_json(api.get(&path, Some(writer)).await, 404).await;
    task.abort();
}
