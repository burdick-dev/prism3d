use super::revisions::{Library, uuid};
use super::*;
use sha2::{Digest, Sha256};

fn plan(location: Uuid) -> Value {
    let initial = Uuid::new_v4();
    json!({
        "import_id": Uuid::new_v4(), "storage_basis": "own_design", "location_id": location,
        "destination": {"type":"new", "initial_entry_id":initial, "title":"Bracket"},
        "entries":[
            {"id":Uuid::new_v4(), "target":{"type":"project"}},
            {"id":initial, "target":{"type":"initial_model"}},
            {"id":Uuid::new_v4(), "target":{"type":"initial_model"}}
        ]
    })
}

fn loose(plan: &Value) -> Form {
    let mut form = Form::new().text("plan", plan.to_string());
    for (i, name) in ["clip.stl", "clip.step", "clip.stl"].iter().enumerate() {
        form = form.part(
            uuid(&plan["entries"][i]["id"]).to_string(),
            Part::bytes(b"identical".to_vec()).file_name(*name),
        );
    }
    form
}

fn additions(item: &Value) -> Value {
    let mut group = plan(uuid(&item["location_id"]));
    group["destination"] = json!({
        "type":"existing", "project_id":item["id"], "generation":1,
        "location_revision":item["location_revision"]
    });
    for entry in group["entries"].as_array_mut().unwrap() {
        entry["target"] = json!({"type":"project"});
    }
    group
}

#[tokio::test]
async fn discovery_is_presentation_for_the_reviewed_listing_not_file_credit() {
    let storage = Rustfs::start().await;
    let api = Api::start(storage.config()).await;
    let writer = Uuid::new_v4();
    let location = local::location(&api, writer).await;
    let mut plan = bundled(location, &["clip.3mf"]);
    plan["destination"]["title"] = Value::Null;
    plan["discovery"] = json!({
        "title":"  Workshop clip ", "snippet":"Fits a rail.",
        "thumbnail_url":"https://models.example/untrusted.png"
    });
    let request = |p: &Value| bundle(p, zip(&[("clip.3mf", &fixture())]));
    response_json(send(&api, writer, request(&plan)).await, 422).await;
    plan["entries"][0]["attribution"] = json!({"source_url":SOURCE});
    let saved = response_json(send(&api, writer, request(&plan)).await, 201).await;
    let path = format!("/{}", uuid(&saved["project_id"]));
    let project = response_json(api.get(&path, Some(writer)).await, 200).await;
    assert_eq!(project["title"], "Workshop clip");
    assert_eq!(project["discovery"]["snippet"], "Fits a rail.");
    assert!(project["discovery"]["thumbnail_url"].is_null());
    let history = response_json(api.get(&format!("{path}/files"), Some(writer)).await, 200).await;
    let credit = &history["files"][0]["revisions"][0]["attribution"];
    assert_eq!(credit["user"], json!({"source_url":SOURCE}));
    assert_eq!(credit["method"], "zip");
    assert_eq!(
        response_json(send(&api, writer, request(&plan)).await, 200).await,
        saved
    );
    plan["discovery"]["title"] = json!("Other");
    response_json(send(&api, writer, request(&plan)).await, 409).await;
    for invalid in ["a\0b".to_owned(), "x".repeat(4097)] {
        plan["discovery"]["title"] = json!(invalid);
        response_json(send(&api, writer, request(&plan)).await, 422).await;
    }
    let mut existing = additions(&project);
    existing["discovery"] = json!({"title":"Not a replacement"});
    response_json(send(&api, writer, loose(&existing)).await, 422).await;
}

#[tokio::test]
async fn a_single_file_receipt_prevents_grouped_additions_with_the_same_id() {
    let storage = Rustfs::start().await;
    let api = Api::start(storage.config()).await;
    let writer = Uuid::new_v4();
    let location = local::location(&api, writer).await;
    let id = Uuid::new_v4();
    let single = local::upload(id, location, "clip.step", b"original");
    let item = response_json(local::send(&api, writer, single).await, 201).await;
    let mut group = additions(&item);
    group["import_id"] = json!(id);
    response_json(send(&api, writer, loose(&group)).await, 409).await;
    let path = format!("/{}/files", project_id(&item));
    let history = response_json(api.get(&path, Some(writer)).await, 200).await;
    assert_eq!(history["generation"], 1);
    assert_eq!(history["files"].as_array().unwrap().len(), 1);
    let lookup = api.get(&format!("/receipts/{id}"), Some(writer)).await;
    assert_eq!(response_json(lookup, 200).await, item);
}

#[tokio::test]
async fn a_grouped_retry_survives_removal_of_the_original_location_after_a_move() {
    let storage = Rustfs::start().await;
    let mut case = moves::LibraryMove::start(&storage, &storage.server.endpoint).await;
    let writer = case.writer;
    let archive = uuid(&case.archive);
    let group = plan(archive);
    let saved = response_json(send(&case.api, writer, loose(&group)).await, 201).await;
    let project = uuid(&saved["project_id"]);
    let destination = case.project["location_id"].clone();
    case.project = response_json(
        case.api.get(&format!("/{project}"), Some(writer)).await,
        200,
    )
    .await;
    case.move_to(writer, &case.project, &destination, 200).await;
    let current = settings::read(&case.api, writer).await;
    let remove = json!({"action":"remove","id":archive,"revision":current["revision"]});
    settings::save(&case.api, Some(writer), remove, 200).await;
    let retry = send(&case.api, writer, loose(&group)).await;
    assert_eq!(response_json(retry, 200).await, saved);
    let fresh = plan(archive);
    response_json(send(&case.api, writer, loose(&fresh)).await, 409).await;
}

#[tokio::test]
async fn a_group_waiting_on_the_project_leaves_settings_available_to_the_policy_writer() {
    let storage = Rustfs::start().await;
    let case = Library::start(&storage).await;
    let group = additions(&case.imported);
    let Some(pool) = case.api.pool().postgres() else {
        // SQLite serializes writers for the whole owner, not individual rows.
        let pool = case.api.pool().sqlite().unwrap();
        let policy = pool.begin_with("BEGIN IMMEDIATE").await.unwrap();
        let before = case.files(case.writer).await;
        response_json(send(&case.api, case.writer, loose(&group)).await, 500).await;
        assert_eq!(case.files(case.writer).await, before);
        policy.commit().await.unwrap();
        response_json(send(&case.api, case.writer, loose(&group)).await, 201).await;
        assert_eq!(case.files(case.writer).await["generation"], 2);
        return;
    };
    let mut policy = pool.begin().await.unwrap();
    sqlx::query("select id from projects where id=$1 for update")
        .bind(case.id)
        .execute(&mut *policy)
        .await
        .unwrap();
    let upload = request(&case.api, case.writer, loose(&group))
        .header("X-Prism3D-Import-Scope", case.writer.to_string());
    let task = tokio::spawn(upload.send());
    // Wait for the actual lock dependency, not an assumed duration of storage.
    sqlx::query(
        "do $wait$
         declare deadline timestamptz := clock_timestamp() + interval '10 seconds';
         begin
             loop
                 perform pg_stat_clear_snapshot();
                 exit when exists (select from pg_stat_activity
                    where datname=current_database() and wait_event_type='Lock'
                      and pg_backend_pid()=any(pg_blocking_pids(pid)));
                 if clock_timestamp() >= deadline then
                     raise exception 'group did not wait for project';
                 end if;
                 perform pg_sleep(0.01);
             end loop;
         end; $wait$",
    )
    .execute(&mut *policy)
    .await
    .unwrap();
    sqlx::query("select revision from project_storage_settings where singleton for update nowait")
        .execute(&mut *policy)
        .await
        .expect("a blocked group must not hold the workshop settings lock");
    policy.commit().await.unwrap();
    response_json(task.await.unwrap().unwrap(), 201).await;
    assert_eq!(case.files(case.writer).await["generation"], 2);
}

fn zip(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    for &(name, bytes) in files {
        zip.start_file(name, SimpleFileOptions::default()).unwrap();
        zip.write_all(bytes).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

fn bundle(plan: &Value, bytes: Vec<u8>) -> Form {
    Form::new()
        .text("plan", plan.to_string())
        .part("bundle", Part::bytes(bytes).file_name("bracket.zip"))
}

fn bundled(location: Uuid, paths: &[&str]) -> Value {
    let mut plan = plan(location);
    let entries: Vec<_> = paths
        .iter()
        .map(|path| {
            json!({
                "id":Uuid::new_v4(), "member":path, "target":{"type":"initial_model"}
            })
        })
        .collect();
    plan["destination"]["initial_entry_id"] = entries[0]["id"].clone();
    plan["entries"] = json!(entries);
    plan
}

#[tokio::test]
async fn zip_preserves_each_representation_and_two_separate_print_profiles() {
    let storage = Rustfs::start().await;
    let api = Api::start(storage.config()).await;
    let writer = Uuid::new_v4();
    let profile = fixture();
    let files: &[(&str, &[u8])] = &[
        ("bracket.FCStd", b"cad"),
        ("bracket.step", b"step"),
        ("bracket.stl", b"mesh"),
        ("PLA/bracket.3mf", &profile),
        ("PETG/bracket.3mf", &profile),
    ];
    let paths: Vec<_> = files.iter().map(|f| f.0).collect();
    let plan = bundled(local::location(&api, writer).await, &paths);
    let bytes = zip(files);
    let digest = hex::encode(Sha256::digest(&bytes));
    let saved = response_json(send(&api, writer, bundle(&plan, bytes)).await, 201).await;
    let project = uuid(&saved["project_id"]);
    let receipt = format!("/receipts/{}", uuid(&plan["import_id"]));
    assert_eq!(
        response_json(api.get(&receipt, Some(writer)).await, 200).await,
        saved
    );
    let history = response_json(
        api.get(&format!("/{project}/files"), Some(writer)).await,
        200,
    )
    .await;
    assert_eq!(history["files"].as_array().unwrap().len(), 5);
    for (i, &(path, original)) in files.iter().enumerate() {
        let entry = &saved["entries"][i];
        assert_eq!(entry["member"], path);
        assert_eq!(entry["bundle_sha256"], digest);
        let revision = uuid(&entry["revision_id"]);
        let url = format!("/{project}/revisions/{revision}/original");
        assert_eq!(
            api.get(&url, Some(writer)).await.bytes().await.unwrap(),
            original
        );
        let file = revisions::file(&history, &entry["file_id"]);
        assert_eq!(file["model_id"], history["models"][0]["id"]);
        assert_eq!(file["revisions"][0]["id"], entry["revision_id"]);
        let origin = if i == 0 { "own_design" } else { "local_upload" };
        assert_eq!(file["revisions"][0]["origin"], origin);
    }
    response_json(
        send(&api, writer, bundle(&plan, b"truncated".to_vec())).await,
        409,
    )
    .await;
}

#[tokio::test]
async fn a_bad_final_member_or_unreviewed_member_writes_nothing() {
    let storage = Rustfs::start().await;
    let api = Api::start(storage.config()).await;
    let writer = Uuid::new_v4();
    let location = local::location(&api, writer).await;
    for (last, reviewed) in [
        ("bad.3mf", "bad.3mf"),
        ("../hidden.stl", "../hidden.stl"),
        ("CLIP.STEP", "CLIP.STEP"),
        ("other.stl", "chosen.stl"),
        ("parts.zip", "parts.zip"),
    ] {
        let plan = bundled(location, &["clip.step", reviewed]);
        let archive = zip(&[("clip.step", b"first"), (last, b"invalid")]);
        response_json(send(&api, writer, bundle(&plan, archive)).await, 422).await;
        let receipt = format!("/receipts/{}", uuid(&plan["import_id"]));
        response_json(api.get(&receipt, Some(writer)).await, 404).await;
    }
    let list = response_json(api.get("", Some(writer)).await, 200).await;
    assert_eq!(list["projects"], json!([]));
    let objects = storage
        .s3
        .list_objects_v2()
        .bucket(&storage.bucket)
        .send()
        .await
        .unwrap();
    assert!(objects.contents().is_empty());
}

fn updates(p: &Value) -> Form {
    let mut form = Form::new().text("plan", p.to_string());
    for (i, name) in ["note.stl", "clip.step", "updated.3mf"].iter().enumerate() {
        form = form.part(
            uuid(&p["entries"][i]["id"]).to_string(),
            Part::bytes(fixture()).file_name(*name),
        );
    }
    form
}

#[tokio::test]
async fn mixed_inputs_can_start_from_a_bundled_profile_and_require_exact_coverage() {
    let storage = Rustfs::start().await;
    let api = Api::start(storage.config()).await;
    let writer = Uuid::new_v4();
    let location = local::location(&api, writer).await;
    let mut plan = bundled(location, &["print.3mf"]);
    let loose_id = Uuid::new_v4();
    plan["entries"].as_array_mut().unwrap().push(json!({
        "id": loose_id, "target":{"type":"initial_model"}
    }));
    let profile = fixture();
    let bytes = zip(&[("print.3mf", &profile)]);
    let attach = |form: Form| {
        form.part(
            loose_id.to_string(),
            Part::bytes(b"mesh".to_vec()).file_name("print.obj"),
        )
    };
    let extra = zip(&[("print.3mf", &profile), ("extra.step", b"extra")]);
    response_json(send(&api, writer, attach(bundle(&plan, extra))).await, 422).await;
    response_json(send(&api, writer, bundle(&plan, bytes.clone())).await, 422).await;
    let repeated = attach(attach(bundle(&plan, bytes.clone())));
    response_json(send(&api, writer, repeated).await, 422).await;
    let request = attach(bundle(&plan, bytes));
    let saved = response_json(send(&api, writer, request).await, 201).await;
    let list = response_json(api.get("", Some(writer)).await, 200).await;
    let project = &list["projects"][0];
    assert_eq!(project["file_name"], "print.3mf");
    assert_eq!(project["file_count"], 2);
    assert_eq!(project["revision_id"], saved["entries"][0]["revision_id"]);
    assert_eq!(project["details"]["file_size"], profile.len());
    assert!(saved["entries"][1].get("bundle_sha256").is_none());
    let manifest = format!("/{}/project.json", project_id(project));
    let directory = response_json(api.get(&manifest, Some(writer)).await, 200).await;
    assert_eq!(directory["files"].as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn a_grouped_request_that_is_not_a_multipart_selection_is_a_bad_request() {
    let storage = Rustfs::start().await;
    let api = Api::start(storage.config()).await;
    let writer = Uuid::new_v4();
    let p = plan(local::location(&api, writer).await);
    let json = api
        .client
        .post(format!("{}/grouped", api.endpoint))
        .header("X-Prism3D-Profile", writer.to_string())
        .header("X-Prism3D-Upload", "1")
        .header("X-Prism3D-Import-Scope", writer.to_string())
        .json(&p)
        .send()
        .await
        .unwrap();
    response_json(json, 400).await;
    let list = response_json(api.get("", Some(writer)).await, 200).await;
    assert_eq!(list["projects"], json!([]));
}

#[tokio::test]
async fn a_malformed_plan_never_falls_back_to_single_file_intake() {
    let storage = Rustfs::start().await;
    let api = Api::start(storage.config()).await;
    let writer = Uuid::new_v4();
    let p = plan(local::location(&api, writer).await);
    let mut invalid = p.clone();
    invalid["destination"]["initial_entry_id"] = json!(Uuid::new_v4());
    response_json(send(&api, writer, loose(&invalid)).await, 422).await;
    invalid = p.clone();
    invalid["destination"]["title"] = json!("  ");
    response_json(send(&api, writer, loose(&invalid)).await, 422).await;
    let oversized = Form::new().text("plan", " ".repeat(65537));
    response_json(send(&api, writer, oversized).await, 413).await;
    invalid = p.clone();
    invalid["entries"] = json!([]);
    let empty = Form::new().text("plan", invalid.to_string());
    response_json(send(&api, writer, empty).await, 422).await;
    let list = response_json(api.get("", Some(writer)).await, 200).await;
    assert_eq!(list["projects"], json!([]));
}

#[tokio::test]
async fn existing_project_checks_generation_model_and_parent_then_publishes_once() {
    let storage = Rustfs::start().await;
    let case = Library::start(&storage).await;
    let history = case.files(case.writer).await;
    let mut plan = plan(uuid(&case.imported["location_id"]));
    plan["destination"] = json!({
        "type":"existing", "project_id":case.id, "generation":history["generation"],
        "location_revision":case.imported["location_revision"]
    });
    let parent = &case.imported["revision_id"];
    plan["entries"][1]["target"] = json!({"type":"model", "model_id":history["models"][0]["id"]});
    plan["entries"][2]["target"] = json!({"type":"revision", "parent_revision_id":parent});
    let submit = |p: &Value| send(&case.api, case.writer, updates(p));
    let mut wrong = plan.clone();
    wrong["entries"][1]["target"]["model_id"] = json!(Uuid::new_v4());
    response_json(submit(&wrong).await, 404).await;
    wrong = plan.clone();
    wrong["destination"]["location_revision"] = json!(Uuid::new_v4());
    response_json(submit(&wrong).await, 409).await;
    response_json(send(&case.api, case.writer, loose(&plan)).await, 422).await;
    assert_eq!(
        case.files(case.writer).await["generation"],
        history["generation"]
    );
    let (a, b) = tokio::join!(submit(&plan), submit(&plan));
    let (created, retry) = if a.status() == 201 { (a, b) } else { (b, a) };
    let saved = response_json(created, 201).await;
    assert_eq!(response_json(retry, 200).await, saved);
    assert_eq!(saved["project_id"], case.id.to_string());
    let after = case.files(case.writer).await;
    assert_eq!(after["generation"], 2);
    assert_eq!(after["files"].as_array().unwrap().len(), 3);
    let updated = revisions::file(&after, &saved["entries"][2]["file_id"]);
    assert_eq!(updated["revisions"][1]["origin"], "parent");
    assert_eq!(updated["revisions"][1]["parent_revision_id"], *parent);
    assert_eq!(
        updated["revisions"][1]["id"],
        saved["entries"][2]["revision_id"]
    );
    let list = response_json(case.api.get("", Some(case.writer)).await, 200).await;
    assert_eq!(list["projects"].as_array().unwrap().len(), 1);
    assert_eq!(list["projects"][0]["revision_id"], *parent);
    plan["import_id"] = json!(Uuid::new_v4());
    response_json(submit(&plan).await, 409).await;
}

pub(super) async fn send(api: &Api, profile: Uuid, form: Form) -> Response {
    request(api, profile, form)
        .header("X-Prism3D-Import-Scope", profile.to_string())
        .send()
        .await
        .unwrap()
}

fn request(api: &Api, profile: Uuid, form: Form) -> reqwest::RequestBuilder {
    api.client
        .post(format!("{}/grouped", api.endpoint))
        .header("X-Prism3D-Profile", profile.to_string())
        .header("X-Prism3D-Upload", "1")
        .multipart(form)
}

#[tokio::test]
async fn grouped_receipts_are_private_and_cannot_be_reused_for_another_selection() {
    let storage = Rustfs::start().await;
    let api = Api::start(storage.config()).await;
    let writer = Uuid::new_v4();
    let location = local::location(&api, writer).await;
    let plan = plan(location);
    let id = uuid(&plan["import_id"]);
    let path = format!("/receipts/{id}");
    let missing_scope = request(&api, writer, loose(&plan)).send().await.unwrap();
    response_json(missing_scope, 412).await;
    let mut invalid = plan.clone();
    // Both targets must be valid so this actually reaches the duplicate-ID check.
    invalid["entries"][2]["id"] = plan["entries"][1]["id"].clone();
    let duplicate = response_json(send(&api, writer, loose(&invalid)).await, 422).await;
    assert_eq!(duplicate["error"], "Give each entry a distinct ID.");
    invalid = plan.clone();
    invalid["storage_basis"] = json!("download");
    response_json(send(&api, writer, loose(&invalid)).await, 422).await;
    invalid = plan.clone();
    invalid["entries"][1]["target"] = json!({"type":"project"});
    response_json(send(&api, writer, loose(&invalid)).await, 422).await;
    let saved = response_json(send(&api, writer, loose(&plan)).await, 201).await;
    response_json(api.get(&path, Some(Uuid::new_v4())).await, 404).await;
    let mut changed = plan.clone();
    changed["entries"][0]["target"] = json!({"type":"initial_model"});
    response_json(send(&api, writer, loose(&changed)).await, 409).await;
    let single = local::upload(id, location, "clip.step", b"identical");
    response_json(local::send(&api, writer, single).await, 409).await;
    response_json(
        api.import(writer, form(id, "Clip", SOURCE, fixture()))
            .await,
        409,
    )
    .await;
    owner_sql!(
        api.pool(),
        sqlx::query("delete from project_members where project_id=$1")
            .bind(uuid(&saved["project_id"])),
        execute
    )
    .unwrap();
    response_json(api.get(&path, Some(writer)).await, 404).await;
    response_json(send(&api, writer, loose(&plan)).await, 404).await;
}

#[tokio::test]
async fn losing_private_access_during_storage_rejects_the_entire_update() {
    let storage = Rustfs::start().await;
    let initial = hex::encode(Sha256::digest(b"initial"));
    let (relay, task, putting, resume) =
        settings::gated_relay(storage.server.endpoint.clone(), move |request| {
            request.method() == reqwest::Method::PUT
                && addresses_part(request.uri().path())
                && !request.uri().path().ends_with(&initial)
        })
        .await;
    let api = Api::start(storage.config_at(&relay)).await;
    let writer = Uuid::new_v4();
    let location = local::location(&api, writer).await;
    let single = local::upload(Uuid::new_v4(), location, "start.step", b"initial");
    let item = response_json(local::send(&api, writer, single).await, 201).await;
    let project = project_id(&item);
    let plan = additions(&item);
    let reader = Uuid::new_v4();
    let (rejected, ()) =
        tokio::join!(send(&api, writer, updates(&plan)), async {
            tokio::time::timeout(Duration::from_secs(10), putting.notified())
                .await
                .unwrap();
            owner_sql!(api.pool(), sqlx::query(
            "insert into project_members(project_id,profile_id,access) values ($1,$2,'read')",
        ).bind(project).bind(reader), execute)
            .unwrap();
            resume.notify_one();
        });
    response_json(rejected, 409).await;
    response_json(send(&api, reader, updates(&plan)).await, 404).await;
    let path = format!("/receipts/{}", uuid(&plan["import_id"]));
    response_json(api.get(&path, Some(writer)).await, 404).await;
    let history = response_json(
        api.get(&format!("/{project}/files"), Some(writer)).await,
        200,
    )
    .await;
    assert_eq!(history["generation"], 1);
    assert_eq!(history["files"].as_array().unwrap().len(), 1);
    task.abort();
}

#[tokio::test]
async fn one_explicit_anchor_and_distinct_files_even_with_equal_names_and_bytes() {
    let storage = Rustfs::start().await;
    let api = Api::start(storage.config()).await;
    let writer = Uuid::new_v4();
    let plan = plan(local::location(&api, writer).await);
    let receipt = response_json(send(&api, writer, loose(&plan)).await, 201).await;
    let project = uuid(&receipt["project_id"]);
    let list = response_json(api.get("", Some(writer)).await, 200).await;
    assert_eq!(list["projects"].as_array().unwrap().len(), 1);
    let item = &list["projects"][0];
    assert_eq!(item["id"], receipt["project_id"]);
    assert_eq!(item["file_count"], 3);
    assert_eq!(item["file_name"], "clip.step");
    let files = response_json(
        api.get(&format!("/{project}/files"), Some(writer)).await,
        200,
    )
    .await;
    assert_eq!(files["generation"], 1);
    assert_eq!(files["files"].as_array().unwrap().len(), 3);
    let entries = receipt["entries"].as_array().unwrap();
    assert_eq!(entries.len(), 3);
    for (i, entry) in entries.iter().enumerate() {
        assert_eq!(entry["id"], plan["entries"][i]["id"]);
        let file = files["files"]
            .as_array()
            .unwrap()
            .iter()
            .find(|file| file["id"] == entry["file_id"])
            .unwrap();
        assert_eq!(file["revisions"][0]["id"], entry["revision_id"]);
        assert_eq!(file["model_id"].is_null(), i == 0);
    }
    assert_eq!(item["revision_id"], entries[1]["revision_id"]);
    assert_ne!(entries[0]["file_id"], entries[2]["file_id"]);
    assert_eq!(
        response_json(send(&api, writer, loose(&plan)).await, 200).await,
        receipt
    );
}
