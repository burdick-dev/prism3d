use super::*;

const POLICIES: &str = "revision-policies";

fn rule(capture: &str) -> Value {
    json!({"capture":capture,"minutes":1,"retention":"last","amount":1,"presentation":"sessions"})
}

async fn settings(case: &Library) -> Value {
    let path = format!("/{}/{POLICIES}", case.id);
    response_json(case.api.get(&path, Some(case.writer)).await, 200).await
}

fn update(state: &Value, policy: Value) -> Value {
    json!({"revision":state["revision"], "kind":"exchange", "policy":policy})
}

async fn configure(case: &Library, capture: &str) -> Value {
    case.put(POLICIES, update(&settings(case).await, rule(capture)), 200)
        .await
}

async fn shared(case: &Library, path: &str, policy: Value) -> Value {
    let url = format!(
        "{}/{POLICIES}{path}",
        case.api.endpoint.trim_end_matches("/library")
    );
    let request = |method| {
        case.api
            .client
            .request(method, &url)
            .header("X-Prism3D-Profile", case.writer.to_string())
            .header("X-Prism3D-Role", "admin")
    };
    let before = response_json(request(Method::GET).send().await.unwrap(), 200).await;
    let response = request(Method::PUT)
        .json(&update(&before, policy))
        .send()
        .await
        .unwrap();
    response_json(response, 200).await
}

#[tokio::test]
async fn rules_inherit_by_kind_and_reject_stale_invalid_and_unauthorized_changes() {
    let storage = Rustfs::start().await;
    let case = Library::start(&storage).await;
    let initial = settings(&case).await;
    assert_eq!(initial["policies"].as_object().unwrap().len(), 8);
    let default = &initial["policies"]["exchange"];
    assert_eq!(default["source"], "default");
    assert_eq!(default["policy"]["capture"], "manual");
    assert_eq!(default["policy"]["retention"], "all");
    assert_eq!(default["policy"]["presentation"], "individual");
    let stale = update(&initial, rule("every"));
    let mut missing = stale.clone();
    missing.as_object_mut().unwrap().remove("policy");
    case.put(POLICIES, missing, 422).await;
    let mut unknown = stale.clone();
    unknown["kind"] = json!("unknown");
    case.put(POLICIES, unknown, 422).await;
    let reader = lineage::add_reader(&case).await;
    let denied = case
        .json_request(reader, Method::PUT, POLICIES, stale.clone())
        .send()
        .await
        .unwrap();
    response_json(denied, 404).await;
    for (key, value) in [
        ("amount", json!(0)),
        ("minutes", json!(1441)),
        ("capture", json!("unknown")),
        ("delete", json!(true)),
    ] {
        let mut bad = stale.clone();
        bad["policy"][key] = value;
        case.put(POLICIES, bad, 422).await;
    }
    let workshop = shared(&case, "", rule("session")).await;
    assert_eq!(workshop["policies"]["exchange"]["source"], "workshop");
    case.put(POLICIES, stale, 409).await;
    let location = format!("/locations/{}", uuid(&case.imported["location_id"]));
    shared(&case, &location, rule("scheduled")).await;
    let own = configure(&case, "manual").await;
    assert_eq!(own["policies"]["exchange"]["source"], "project");
    assert_eq!(own["policies"]["source"], *default);
    let reset = case.put(POLICIES, update(&own, Value::Null), 200).await;
    assert_eq!(
        reset["policies"]["exchange"],
        json!({"source":"location","policy":rule("scheduled")})
    );
    shared(&case, &location, Value::Null).await;
    assert_eq!(settings(&case).await["policies"], workshop["policies"]);
}

#[tokio::test]
async fn a_due_scheduled_checkpoint_rechecks_s3_bytes_and_restarts_the_interval() {
    let storage = Rustfs::start().await;
    let case = Library::start(&storage).await;
    let source = case
        .save(upload(Uuid::new_v4(), "mount.step", b"base", None), 201)
        .await;
    let info = status(&case.api, case.id, case.writer).await;
    let folder = ready_directory(&info, &case.imported["location_id"]);
    let path = "Models/mount.step";
    let key = format!("{folder}/{path}");
    configure(&case, "scheduled").await;
    let update = if case.api.pool().postgres().is_some() {
        "update project_file_revisions set saved_at=now()-interval '2 minutes' where id=$1"
    } else {
        "update project_file_revisions
         set saved_at=strftime('%Y-%m-%dT%H:%M:%f000Z','now','-2 minutes') where id=$1"
    };
    owner_sql!(
        case.api.pool(),
        sqlx::query(update).bind(uuid(&source["revision_id"])),
        execute
    )
    .unwrap();
    overwrite_blob(&storage, &key, ByteStream::from_static(b"one")).await;
    let first = case.settled_scan().await;
    assert_eq!(first["capture"]["paths"], json!([path]));
    let mut save = approval(&first, "modified", path);
    save["automatic"] = first["capture"]["revision"].clone();
    overwrite_blob(&storage, &key, ByteStream::from_static(b"two")).await;
    case.reject(&save).await;
    let next = case.settled_scan().await;
    save["change"] = approval(&next, "modified", path)["change"].clone();
    let receipt = case.apply(&save).await;
    let history = case.files(case.writer).await;
    let saved = &file(&history, &source["file_id"])["revisions"][1];
    assert_external_revision(&case, saved, &receipt, &source["revision_id"], b"two").await;
    assert_eq!(saved["session"], 2);
    overwrite_blob(&storage, &key, ByteStream::from_static(b"three")).await;
    let early = case.settled_scan().await;
    assert_eq!(early["changes"][0]["kind"], "modified");
    assert_eq!(early["capture"]["paths"], json!([]));
}

#[tokio::test]
async fn automatic_edits_require_a_current_policy_and_leave_untracked_files_for_review() {
    let storage = Rustfs::start().await;
    let (case, _root, directory) = Library::on_disk(&storage).await;
    let base = case
        .save(upload(Uuid::new_v4(), "mount.step", b"base", None), 201)
        .await;
    let path = "Models/mount.step";
    write_settled(&directory.join(path), b"edit").await;
    write_settled(&directory.join("Models/other.step"), b"other").await;
    assert!(case.settled_scan().await["capture"].is_null());
    let every = configure(&case, "every").await;
    let scan = case.settled_scan().await;
    assert_eq!(scan["capture"]["paths"], json!([path]));
    let mut save = approval(&scan, "modified", path);
    save["automatic"] = every["revision"].clone();
    let mut add = approval(&scan, "new", "Models/other.step");
    add["automatic"] = every["revision"].clone();
    case.reject(&add).await;
    configure(&case, "manual").await;
    case.reject(&save).await;
    configure(&case, "scheduled").await;
    let early = case.settled_scan().await;
    assert_eq!(early["capture"]["paths"], json!([]));
    save["automatic"] = early["capture"]["revision"].clone();
    case.reject(&save).await;
    configure(&case, "session").await;
    let ready = case.settled_scan().await;
    assert_eq!(ready["capture"]["paths"], json!([path]));
    save["automatic"] = ready["capture"]["revision"].clone();
    let receipt = case.apply(&save).await;
    case.reject(&save).await;
    let history = case.files(case.writer).await;
    let revisions = &file(&history, &base["file_id"])["revisions"];
    assert_eq!(revisions[1]["origin"], "external");
    assert_eq!(revisions[1]["automatic"], true);
    assert_eq!(revisions[1]["session"], 1);
    assert_external_revision(
        &case,
        &revisions[1],
        &receipt,
        &base["revision_id"],
        b"edit",
    )
    .await;
    let reviewed: bool = owner_sql!(
        case.api.pool(),
        sqlx::query_scalar(
            "select reviewed_by is not null from project_file_revisions where id=$1",
        )
        .bind(uuid(&receipt["revision_id"])),
        fetch_one
    )
    .unwrap();
    assert!(!reviewed);
}

async fn reviewed_assembly(storage: &Rustfs) -> (Library, Value) {
    let api = Api::start(storage.config()).await;
    let writer = Uuid::new_v4();
    let mut group = credit::selection(local::location(&api, writer).await);
    let entries = group["entries"].as_array_mut().unwrap();
    for _ in 0..2 {
        let mut entry = entries[0].clone();
        entry["id"] = json!(Uuid::new_v4());
        entries.push(entry);
    }
    let mut form = Form::new().text("plan", group.to_string());
    let names = ["derived.step", "base.step", "middle.step", "permitted.step"];
    for (index, name) in names.into_iter().enumerate() {
        form = form.part(
            uuid(&group["entries"][index]["id"]).to_string(),
            Part::bytes(b"original".to_vec()).file_name(name),
        );
    }
    let saved = response_json(grouped::send(&api, writer, form).await, 201).await;
    let case = credit::open(api, writer, &saved).await;
    credit::legacy_review(&case, &saved["entries"][1]["revision_id"]).await;
    for (output, input) in [(2, 1), (0, 2)] {
        let path = format!(
            "revisions/{}/inputs",
            uuid(&saved["entries"][output]["revision_id"])
        );
        let source = &saved["entries"][input]["revision_id"];
        case.put(&path, json!({"revision_ids":[source]}), 200).await;
    }
    (case, saved["entries"][3]["file_id"].clone())
}

#[tokio::test]
async fn automatic_capture_is_independent_of_legacy_reviews_on_transitive_inputs() {
    let storage = Rustfs::start().await;
    let (case, permitted_file) = reviewed_assembly(&storage).await;
    let writer = case.writer;
    configure(&case, "every").await;
    let info = status(&case.api, case.id, writer).await;
    let directory = info["directory"].as_str().unwrap();
    let base = "Models/Model 1/base.step";
    let derived = "Models/Model 1/derived.step";
    let permitted = "Models/Model 1/permitted.step";
    for path in [base, derived, permitted] {
        let key = format!("{directory}/{path}");
        overwrite_blob(&storage, &key, ByteStream::from_static(b"edit")).await;
    }

    let scan = case.settled_scan().await;
    let due = scan["capture"]["paths"].as_array().unwrap();
    assert_eq!(due.len(), 3);
    for path in [base, derived, permitted] {
        assert!(due.contains(&json!(path)));
    }
    let mut save = approval(&scan, "modified", permitted);
    save["automatic"] = scan["capture"]["revision"].clone();
    let receipt = case.apply(&save).await;
    assert_eq!(receipt["file_id"], permitted_file);
    let remaining = case.settled_scan().await;
    assert_eq!(remaining["capture"]["paths"].as_array().unwrap().len(), 2);
    assert_eq!(remaining["changes"].as_array().unwrap().len(), 2);
    let mut save = approval(&remaining, "modified", derived);
    save["automatic"] = remaining["capture"]["revision"].clone();
    case.apply(&save).await;
}

#[tokio::test]
async fn retention_preview_respects_pins_and_inputs_and_never_drops_downloads() {
    let storage = Rustfs::start().await;
    let case = Library::start(&storage).await;
    configure(&case, "manual").await;
    let save = |parent| upload(Uuid::new_v4(), "mount.step", b"part", parent);
    let base = case.save(save(None), 201).await;
    let second = case.save(save(Some(uuid(&base["revision_id"]))), 201).await;
    let middle = uuid(&second["revision_id"]);
    case.save(save(Some(middle)), 201).await;
    let history = case.files(case.writer).await;
    let revisions = &file(&history, &base["file_id"])["revisions"];
    assert_eq!(revisions[0]["retention"], "protected");
    assert_eq!(revisions[1]["retention"], "outside");
    assert_eq!(revisions[2]["retention"], "protected");
    let path = format!("revisions/{middle}/pin");
    let reader = lineage::add_reader(&case).await;
    let denied = case
        .json_request(reader, Method::PUT, &path, json!({"pinned":true}))
        .send()
        .await
        .unwrap();
    response_json(denied, 404).await;
    case.put(&path, json!({"pinned":true}), 200).await;
    let pinned = case.files(reader).await;
    let revision = &file(&pinned, &base["file_id"])["revisions"][1];
    assert_eq!(revision["pinned"], true);
    assert_eq!(revision["retention"], "protected");
    case.put(&path, json!({"pinned":false}), 200).await;
    let url = format!("/{}/revisions/{middle}/original", case.id);
    assert_eq!(
        case.api
            .get(&url, Some(reader))
            .await
            .bytes()
            .await
            .unwrap(),
        b"part".as_slice()
    );
    let inputs = format!("revisions/{}/inputs", uuid(&case.imported["revision_id"]));
    case.put(&inputs, json!({"revision_ids":[middle]}), 200)
        .await;
    let used = case.files(reader).await;
    assert_eq!(
        file(&used, &base["file_id"])["revisions"][1]["retention"],
        "protected"
    );
}
