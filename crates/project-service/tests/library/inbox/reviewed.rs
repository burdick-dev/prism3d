use super::*;

async fn plan(inbox: &Inbox) -> Value {
    let location = inbox.connect().await;
    inbox.put(&fixture()).await;
    let version = inbox.version().await;
    let mut plan = rights::selection(Uuid::parse_str(&location).unwrap());
    plan["entries"][1]["inbox"] = json!({
        "name":"My models", "file_name":FILE_NAME, "version":version
    });
    plan["destination"]["initial_entry_id"] = plan["entries"][1]["id"].clone();
    plan
}

fn mixed(plan: &Value) -> Form {
    Form::new().text("plan", plan.to_string()).part(
        plan["entries"][0]["id"].as_str().unwrap().to_owned(),
        Part::bytes(b"CAD".to_vec()).file_name("part.step"),
    )
}

async fn submit(inbox: &Inbox, plan: &Value, status: u16) -> Value {
    response_json(
        grouped::send(&inbox.api, inbox.profile, mixed(plan)).await,
        status,
    )
    .await
}

#[tokio::test]
async fn a_reviewed_inbox_and_device_group_replays_without_reopening_the_source() {
    let inbox = Inbox::start().await;
    let mut plan = plan(&inbox).await;
    let saved = submit(&inbox, &plan, 201).await;
    let original = inbox.directory.path().join("input").join(FILE_NAME);
    assert_eq!(fs::read(&original).await.unwrap(), fixture());
    fs::remove_file(original).await.unwrap();
    assert_eq!(submit(&inbox, &plan, 200).await, saved);
    let path = format!("/receipts/{}", plan["import_id"].as_str().unwrap());
    let lookup = inbox.api.get(&path, Some(inbox.profile)).await;
    assert_eq!(response_json(lookup, 200).await, saved);
    let list = response_json(inbox.api.get("", Some(inbox.profile)).await, 200).await;
    let project = &list["projects"][0];
    assert_eq!(project["id"], saved["project_id"]);
    assert_eq!(project["revision_id"], saved["entries"][1]["revision_id"]);
    originals::assert_bytes(&inbox.api, inbox.profile, project, &fixture()).await;
    let path = format!("/{}/files", project_id(project));
    let history = response_json(inbox.api.get(&path, Some(inbox.profile)).await, 200).await;
    assert_eq!(history["generation"], 1);
    for (i, method) in ["device", "inbox"].into_iter().enumerate() {
        let entry = &saved["entries"][i];
        let file = revisions::file(&history, &entry["file_id"]);
        let rev = &file["revisions"][0];
        assert_eq!(rev["attribution"]["method"], method);
        assert_eq!(
            rev["attribution"]["user"],
            plan["entries"][i]["attribution"]
        );
        assert_eq!(rev["permissions"]["in_scope"], true);
    }
    for private in [
        "My models",
        plan["entries"][1]["inbox"]["version"].as_str().unwrap(),
        "Private permission",
    ] {
        assert!(!history.to_string().contains(private));
        assert!(!saved.to_string().contains(private));
    }
    for field in ["name", "file_name", "version"] {
        let mut changed = plan.clone();
        changed["entries"][1]["inbox"][field] = json!("different");
        submit(&inbox, &changed, 409).await;
    }
    plan["import_id"] = json!(Uuid::new_v4());
    submit(&inbox, &plan, 422).await;
}

#[tokio::test]
async fn inbox_access_version_and_review_are_required_before_publishing_any_entry() {
    let inbox = Inbox::start().await;
    let plan = plan(&inbox).await;
    let unauthorized = grouped::send(&inbox.api, Uuid::new_v4(), mixed(&plan)).await;
    response_json(unauthorized, 422).await;
    let mut invalid = plan.clone();
    invalid["entries"][1]["permission"]["uses"]["editable_copy"] = json!("restricted");
    submit(&inbox, &invalid, 403).await;
    let mut unchecked = plan.clone();
    unchecked["storage_basis"] = json!("own_design");
    for entry in unchecked["entries"].as_array_mut().unwrap() {
        let fields = entry.as_object_mut().unwrap();
        fields.remove("permission");
        fields.remove("attribution");
    }
    submit(&inbox, &unchecked, 403).await;
    let mut ambiguous = plan.clone();
    ambiguous["entries"][1]["member"] = json!("part.3mf");
    submit(&inbox, &ambiguous, 422).await;
    let id = plan["entries"][1]["id"].as_str().unwrap().to_owned();
    let duplicate = mixed(&plan).part(id, Part::bytes(fixture()).file_name(FILE_NAME));
    response_json(
        grouped::send(&inbox.api, inbox.profile, duplicate).await,
        422,
    )
    .await;
    inbox.put(b"changed").await;
    submit(&inbox, &plan, 422).await;
    let mut broken = plan.clone();
    broken["entries"][1]["inbox"]["version"] = json!(inbox.version().await);
    submit(&inbox, &broken, 422).await;
    let path = format!("/receipts/{}", plan["import_id"].as_str().unwrap());
    response_json(inbox.api.get(&path, Some(inbox.profile)).await, 404).await;
    let list = response_json(inbox.api.get("", Some(inbox.profile)).await, 200).await;
    assert_eq!(list["projects"], json!([]));
    let mut output = fs::read_dir(inbox.directory.path().join("output"))
        .await
        .unwrap();
    assert!(output.next_entry().await.unwrap().is_some()); // location marker
    assert!(output.next_entry().await.unwrap().is_none());
}
