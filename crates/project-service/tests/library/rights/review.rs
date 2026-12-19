use super::*;

pub(crate) async fn declare(case: &Library, revision: Uuid, declaration: &Value) -> Response {
    let body = json!({
        "location_revision": case.imported["location_revision"],
        "permission": declaration
    });
    case.json_request(
        case.writer,
        Method::PUT,
        &format!("revisions/{revision}/permission"),
        body,
    )
    .header("X-Prism3D-Import-Scope", case.writer.to_string())
    .header("X-Prism3D-Upload", "1")
    .send()
    .await
    .unwrap()
}

#[tokio::test]
async fn a_saved_edit_can_be_reviewed_once_without_inheriting_or_replacing_a_grant() {
    let storage = Rustfs::start().await;
    let (api, writer, plan) = start(&storage).await;
    let receipt = submit(&api, writer, &plan, 201).await;
    let case = open(api, writer, &receipt).await;
    let parent = uuid(&receipt["entries"][0]["revision_id"]);
    let edit = |from| upload(Uuid::new_v4(), "part.step", b"edited", Some(from));
    let saved = case.save(edit(parent), 201).await;
    let child = uuid(&saved["revision_id"]);
    let pending = working::status(&case.api, case.id, writer).await;
    assert_eq!(pending["ready"], false);
    case.api.prepare_directory(case.id, writer, 403).await;
    case.save(edit(child), 403).await;
    let id = snapshot_export::snapshot(&case.api, case.id, writer).await;
    let path = format!("/{}/snapshots/{id}", case.id);
    let before = response_json(case.api.get(&path, Some(writer)).await, 200).await;
    assert_eq!(before["zip_export"], "unknown");
    let grant = permission();
    let first = declare(&case, child, &grant).await;
    assert_eq!(first.status(), 204);
    let ready = case.api.prepare_directory(case.id, writer, 200).await;
    assert_eq!(ready["ready"], true);
    assert_eq!(declare(&case, child, &grant).await.status(), 204);
    let mut different = grant.clone();
    different["evidence"]["reference"] = json!("Replacement");
    response_json(declare(&case, child, &different).await, 409).await;
    response_json(declare(&case, parent, &grant).await, 409).await;
    let after = response_json(case.api.get(&path, Some(writer)).await, 200).await;
    assert_eq!(after["zip_export"], "allowed");
    assert_eq!(after["restore"], "allowed");
    assert_eq!(before["generation"], after["generation"]);
    assert!(!after.to_string().contains(PROOF));
    let download = case
        .api
        .get(&format!("{path}/download"), Some(writer))
        .await;
    assert_eq!(download.status(), 200);
    restore(&case, id, 201).await;
    case.save(edit(child), 201).await;
}

#[tokio::test]
async fn escaped_evidence_fits_the_same_budget_as_a_grouped_plan() {
    let storage = Rustfs::start().await;
    let case = Library::start(&storage).await;
    let revision = uuid(&case.imported["revision_id"]);
    let mut grant = permission();
    grant["evidence"]["granted_by"] = json!("\"".repeat(4096));
    grant["evidence"]["reference"] = json!("\\".repeat(4096));
    let result = declare(&case, revision, &grant).await;
    assert_eq!(result.status(), 204);
    grant["evidence"]["reference"] = json!("x".repeat(4097));
    response_json(declare(&case, revision, &grant).await, 422).await;
}

#[tokio::test]
async fn a_review_cannot_commit_while_a_move_is_copying_the_unreviewed_project() {
    let storage = Rustfs::start().await;
    let (relay, task, reading, resume) =
        settings::gated_rustfs_relay(storage.server.endpoint.clone(), Method::GET).await;
    let case = moves::LibraryMove::start(&storage, &relay).await;
    let project = project_id(&case.project);
    let revision = uuid(&case.project["revision_id"]);
    let path = format!("revisions/{revision}/permission");
    let body = json!({
        "location_revision":case.project["location_revision"],
        "permission":permission()
    });
    let request = case
        .api
        .project_request(Method::PUT, project, &path)
        .header("X-Prism3D-Profile", case.writer.to_string())
        .header("X-Prism3D-Import-Scope", case.writer.to_string())
        .header("X-Prism3D-Upload", "1")
        .json(&body);
    let (_, refusal) = tokio::join!(
        case.move_to(case.writer, &case.project, &case.archive, 200),
        async {
            tokio::time::timeout(Duration::from_secs(10), reading.notified())
                .await
                .unwrap();
            let response = request.send().await.unwrap();
            resume.notify_one();
            response
        }
    );
    response_json(refusal, 409).await;
    task.abort();
}

#[tokio::test]
async fn reviews_require_current_private_writer_scope_and_the_exact_location() {
    let storage = Rustfs::start().await;
    let (api, writer, plan) = start(&storage).await;
    let receipt = submit(&api, writer, &plan, 201).await;
    let case = open(api, writer, &receipt).await;
    let saved = case
        .save(upload(Uuid::new_v4(), "part.step", b"new", None), 201)
        .await;
    let revision = uuid(&saved["revision_id"]);
    let route = format!("revisions/{revision}/permission");
    let request = |actor: Uuid, scope: Uuid, binding: Uuid| {
        case.json_request(
            actor,
            Method::PUT,
            &route,
            json!({"location_revision":binding,"permission":permission()}),
        )
        .header("X-Prism3D-Import-Scope", scope.to_string())
        .header("X-Prism3D-Upload", "1")
        .send()
    };
    let current = uuid(&case.imported["location_revision"]);
    let stale = request(writer, writer, Uuid::new_v4()).await.unwrap();
    response_json(stale, 409).await;
    let wrong_scope = request(writer, Uuid::new_v4(), current).await.unwrap();
    response_json(wrong_scope, 412).await;
    let reader = lineage::add_reader(&case).await;
    response_json(request(reader, reader, current).await.unwrap(), 404).await;
    response_json(request(writer, writer, current).await.unwrap(), 409).await;
    let history = case.files(writer).await;
    assert!(file(&history, &saved["file_id"])["revisions"][0]["permissions"].is_null());
}
