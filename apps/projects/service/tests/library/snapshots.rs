use super::revisions::{Library, file, upload, uuid};
use super::*;
use reqwest::Method;

#[path = "snapshots/restore.rs"]
mod restoration;

fn snapshot(history: &Value, name: &str) -> Value {
    json!({
        "request_id": Uuid::new_v4(), "generation": history["generation"],
        "name": name, "release": false
    })
}

fn restore(project: &Value) -> Value {
    json!({
        "request_id": Uuid::new_v4(), "title": "Desk bracket copy",
        "location_revision": project["location_revision"]
    })
}

async fn post(case: &Library, path: &str, body: &Value, status: u16) -> Value {
    let request = case.json_request(case.writer, Method::POST, path, body.clone());
    response_json(request.send().await.unwrap(), status).await
}

async fn concurrent_retries(case: &Library, path: &str, body: &Value) -> Value {
    let submit = || {
        case.json_request(case.writer, Method::POST, path, body.clone())
            .send()
    };
    let (a, b) = tokio::join!(submit(), submit());
    let (a, b) = (a.unwrap(), b.unwrap());
    let (created, replay) = if a.status() == 201 { (a, b) } else { (b, a) };
    let receipt = response_json(created, 201).await;
    assert_eq!(response_json(replay, 200).await, receipt);
    receipt
}

async fn get(case: &Library, path: &str) -> Value {
    let path = format!("/{}/{}", case.id, path);
    response_json(case.api.get(&path, Some(case.writer)).await, 200).await
}

async fn private_blobs(storage: &Rustfs) -> Vec<String> {
    let list = storage
        .s3
        .list_objects_v2()
        .bucket(&storage.bucket)
        .send()
        .await
        .unwrap();
    list.contents()
        .iter()
        .map(|object| object.key().unwrap().to_owned())
        .filter(|path| path.split('/').next() != Some("Projects"))
        .collect()
}

#[tokio::test]
async fn capture_freezes_the_display_title_but_a_restored_title_is_explicit() {
    let storage = Rustfs::start().await;
    let api = Api::start(storage.config()).await;
    let writer = Uuid::new_v4();
    let title = "café print";
    let form = form(Uuid::new_v4(), title, SOURCE, presentation::rich_fixture());
    let imported = response_json(api.import(writer, form).await, 201).await;
    presentation::remove_projection(&api, &imported).await;
    let case = Library {
        id: project_id(&imported),
        api,
        writer,
        imported,
    };
    let before = private_blobs(&storage).await;
    assert!(!before.is_empty());
    let history = case.files(writer).await;
    let early = post(&case, "snapshots", &snapshot(&history, "Before"), 201).await;
    let url = format!("/{}", case.id);
    let shown = response_json(case.api.get(&url, Some(writer)).await, 200).await;
    assert_eq!(shown["title"], "Embedded chameleon");
    let late = post(&case, "snapshots", &snapshot(&history, "After"), 201).await;
    for (summary, expected) in [(early, title), (late, "Embedded chameleon")] {
        let path = format!("snapshots/{}", uuid(&summary["id"]));
        assert_eq!(get(&case, &path).await["title"], expected);
        case.put(&format!("{path}/release"), json!({}), 200).await;
        let mut body = restore(&case.imported);
        body["title"] = json!(title);
        let receipt = post(&case, &format!("{path}/restore"), &body, 201).await;
        let copy = format!("/{}", uuid(&receipt["project_id"]));
        let restored = response_json(case.api.get(&copy, Some(writer)).await, 200).await;
        assert_eq!(restored["title"], title);
        assert_eq!(restored["details"]["has_cover"], true);
        assert_eq!(private_blobs(&storage).await, before);
    }
}

async fn assert_first(case: &Library, first: &Value, before: &Value) {
    let stored = [
        "select created_at = $2::timestamptz from project_snapshots where id = $1",
        "select created_at = $2 from project_snapshots where id = $1",
    ];
    let timestamp = &first["created_at"];
    assert!(
        is_stored_time(case.api.pool(), stored, uuid(&first["id"]), timestamp).await,
        "{timestamp}"
    );
    assert_eq!(
        *first,
        json!({
            "id": uuid(&first["id"]), "created_by": case.writer, "created_at": timestamp,
            "name": "First", "description": "Before drilling", "release": false,
            "generation": before["generation"], "file_count": 1
        })
    );
}

#[tokio::test]
async fn retries_name_one_generation_and_release_never_recaptures_the_files() {
    let storage = Rustfs::start().await;
    let case = Library::start(&storage).await;
    let before = case.files(case.writer).await;
    let mut request = snapshot(&before, "  First  ");
    request["description"] = json!("Before drilling");
    let mut first = concurrent_retries(&case, "snapshots", &request).await;
    assert_first(&case, &first, &before).await;
    let path = format!("snapshots/{}", uuid(&first["id"]));
    let mut original = get(&case, &path).await;
    for (key, value) in first.as_object().unwrap() {
        assert_eq!(original.get(key), Some(value));
    }
    assert_eq!(original["files"].as_array().unwrap().len(), 1);
    assert_eq!(
        original["files"][0]["revision_id"],
        case.imported["revision_id"]
    );
    assert_eq!(original["dependencies"], json!([]));

    let parent = Some(uuid(&case.imported["revision_id"]));
    let branch = |name| upload(Uuid::new_v4(), name, &fixture(), parent);
    case.save(branch("unused.3mf"), 201).await;
    let edited = case.save(branch("drilled.3mf"), 201).await;
    let added = case
        .save(upload(Uuid::new_v4(), "bit.step", b"drill", None), 201)
        .await;
    assert_eq!(post(&case, "snapshots", &request, 200).await, first);
    post(&case, "snapshots", &snapshot(&before, "Stale"), 409).await;
    let after = case.files(case.writer).await;
    post(&case, "snapshots", &snapshot(&after, "FIRST"), 409).await;
    for (key, value) in [
        ("generation", after["generation"].clone()),
        ("name", json!("Other")),
        ("description", json!(null)),
        ("release", json!(true)),
    ] {
        let mut changed = request.clone();
        changed[key] = value;
        post(&case, "snapshots", &changed, 409).await;
    }
    let mut next = snapshot(&after, "Drilled");
    next["release"] = json!(true);
    let second = post(&case, "snapshots", &next, 201).await;
    assert_eq!(second["release"], true);
    assert_eq!(second.get("description"), Some(&Value::Null));
    let current = get(&case, &format!("snapshots/{}", uuid(&second["id"]))).await;
    assert_eq!(current["files"].as_array().unwrap().len(), 2);
    assert_eq!(
        file(&current, &added["file_id"])["revision_id"],
        added["revision_id"]
    );
    let plate = file(&current, &original["files"][0]["id"]);
    assert_eq!(plate["revision_id"], edited["revision_id"]);
    assert_eq!(plate["file_name"], "drilled.3mf");
    assert_eq!(
        current["dependencies"], original["files"],
        "exclude the unused branch"
    );

    first["release"] = json!(true);
    original["release"] = json!(true);
    case.put(&format!("{path}/release"), json!({"generation": 42}), 422)
        .await;
    for _ in 0..2 {
        assert_eq!(
            case.put(&format!("{path}/release"), json!({}), 200).await,
            first
        );
    }
    assert_eq!(get(&case, &path).await, original);
    assert_eq!(post(&case, "snapshots", &request, 200).await, first);
    assert_eq!(
        get(&case, "snapshots").await["snapshots"],
        json!([second, first])
    );
}

#[tokio::test]
async fn restored_history_omits_sibling_branches_and_rechecks_access_on_retry() {
    let storage = Rustfs::start().await;
    let case = Library::start(&storage).await;
    let parent = Some(uuid(&case.imported["revision_id"]));
    let branch = |name| upload(Uuid::new_v4(), name, &fixture(), parent);
    case.save(branch("unused.3mf"), 201).await;
    case.save(branch("selected.3mf"), 201).await;
    let history = case.files(case.writer).await;
    let captured = post(&case, "snapshots", &snapshot(&history, "Plate"), 201).await;
    let path = format!("snapshots/{}/restore", uuid(&captured["id"]));
    let request = restore(&case.imported);
    let receipt = post(&case, &path, &request, 201).await;
    let copy = uuid(&receipt["project_id"]);
    let response = case
        .api
        .get(&format!("/{copy}/files"), Some(case.writer))
        .await;
    let files = response_json(response, 200).await;
    let restored = files["files"][0]["revisions"].as_array().unwrap();
    assert_eq!(restored.len(), 2);
    assert_eq!(restored[1]["file_name"], "selected.3mf");
    assert_eq!(restored[1]["parent_revision_id"], restored[0]["id"]);
    assert_eq!(restored[0]["origin"], "manual_import");
    assert_eq!(restored[1]["origin"], "parent");
    let mut changed = request.clone();
    changed["location_revision"] = json!(Uuid::new_v4());
    post(&case, &path, &changed, 409).await;
    let other = post(&case, "snapshots", &snapshot(&history, "Other"), 201).await;
    let other_path = format!("snapshots/{}/restore", uuid(&other["id"]));
    post(&case, &other_path, &request, 409).await;
    for access in ["read", "write"] {
        owner_sql!(
            case.api.pool(),
            sqlx::query("update project_members set access=$2 where project_id=$1")
                .bind(case.id)
                .bind(access),
            execute
        )
        .unwrap();
        post(
            &case,
            &path,
            &request,
            if access == "read" { 404 } else { 200 },
        )
        .await;
    }
    owner_sql!(
        case.api.pool(),
        sqlx::query("delete from project_members where project_id=$1").bind(copy),
        execute
    )
    .unwrap();
    post(&case, &path, &request, 404).await;
}

#[tokio::test]
async fn invalid_snapshot_and_restore_requests_leave_no_extra_records() {
    let storage = Rustfs::start().await;
    let case = Library::start(&storage).await;
    let history = case.files(case.writer).await;
    let mut invalid = snapshot(&history, "Notes");
    invalid["description"] = json!("x".repeat(2001));
    for body in [
        json!({"revision_ids": [case.imported["revision_id"]]}),
        snapshot(&history, "   "),
        snapshot(&history, &"x".repeat(101)),
        invalid,
    ] {
        post(&case, "snapshots", &body, 422).await;
    }
    assert_eq!(get(&case, "snapshots").await["snapshots"], json!([]));
    let summary = post(&case, "snapshots", &snapshot(&history, "Draft"), 201).await;
    let restore_path = format!("snapshots/{}/restore", uuid(&summary["id"]));
    for title in [" ".to_owned(), "x".repeat(161)] {
        let mut body = restore(&case.imported);
        body["title"] = json!(title);
        post(&case, &restore_path, &body, 422).await;
    }
    let list = response_json(case.api.get("", Some(case.writer)).await, 200).await;
    assert_eq!(list["projects"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn readers_can_inspect_but_only_writers_can_create_release_or_restore() {
    let storage = Rustfs::start().await;
    let case = Library::start(&storage).await;
    let reader = lineage::add_reader(&case).await;
    let history = case.files(reader).await;
    let summary = post(&case, "snapshots", &snapshot(&history, "Draft"), 201).await;
    let path = format!("snapshots/{}", uuid(&summary["id"]));
    let detail = get(&case, &path).await;
    let outsider = Uuid::new_v4();
    for (route, expected) in [
        ("snapshots", json!({"snapshots": [summary]})),
        (&path, detail),
    ] {
        let url = format!("/{}/{route}", case.id);
        assert_eq!(
            response_json(case.api.get(&url, Some(reader)).await, 200).await,
            expected
        );
        response_json(case.api.get(&url, Some(outsider)).await, 404).await;
        response_json(case.api.get(&url, None).await, 401).await;
    }
    let restore_path = format!("{path}/restore");
    let fresh = case.files(case.writer).await;
    for (method, route, body) in [
        (Method::POST, "snapshots", snapshot(&fresh, "Denied")),
        (Method::PUT, &format!("{path}/release"), json!({})),
        (Method::POST, &restore_path, restore(&case.imported)),
    ] {
        for profile in [reader, outsider] {
            let request = case.json_request(profile, method.clone(), route, body.clone());
            response_json(request.send().await.unwrap(), 404).await;
        }
        let anonymous = case.api.project_request(method, case.id, route).json(&body);
        response_json(anonymous.send().await.unwrap(), 401).await;
    }
    assert_eq!(get(&case, "snapshots").await["snapshots"], json!([summary]));
}
