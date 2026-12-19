use super::*;

async fn review(case: &LibraryMove, route: &str, body: Value) -> Response {
    case.api
        .project_request(Method::POST, project_id(&case.project), route)
        .header("X-Prism3D-Profile", case.writer.to_string())
        .json(&body)
        .send()
        .await
        .unwrap()
}

#[tokio::test]
async fn returning_to_a_location_preserves_the_actual_parent_of_an_old_working_copy() {
    let storage = Rustfs::start().await;
    let case = LibraryMove::start(&storage, &storage.server.endpoint).await;
    let id = project_id(&case.project);
    let first = response_json(case.save_step(Uuid::new_v4(), None, b"one").await, 201).await;
    let moved = case
        .move_to(case.writer, &case.project, &case.archive, 200)
        .await;
    let info = status(&case.api, id, case.writer).await;
    let directory = ready_directory(&info, &case.archive);
    let path = "Models/mount.step";
    write_settled(&case.root.path().join(directory).join(path), b"two").await;
    let scan = response_json(review(&case, SCAN, json!({})).await, 200).await;
    let change = approval(&scan, "modified", path);
    let second = response_json(review(&case, APPLY, change).await, 200).await;
    response_json(
        case.save_step(Uuid::new_v4(), Some(&second), b"three")
            .await,
        201,
    )
    .await;
    case.move_to(case.writer, &moved, &case.project["location_id"], 200)
        .await;
    let scan = response_json(review(&case, SCAN, json!({})).await, 200).await;
    assert_eq!(scan["changes"], json!([]));
    let key = format!("{directory}/{path}");
    overwrite_blob(
        &storage,
        &key,
        ByteStream::from_static(b"edited in original bucket"),
    )
    .await;
    let scan = response_json(review(&case, SCAN, json!({})).await, 200).await;
    let old = &scan["changes"][0];
    assert_eq!(old["path"], path);
    assert_eq!(old["revision_id"], first["revision_id"]);
}

#[tokio::test]
async fn moving_during_a_restore_never_recreates_a_file_at_the_old_location() {
    let storage = Rustfs::start().await;
    let (relay, task, reading, resume) =
        settings::gated_rustfs_relay(storage.server.endpoint.clone(), Method::GET).await;
    let case = LibraryMove::start(&storage, &relay).await;
    let info = status(&case.api, project_id(&case.project), case.writer).await;
    let directory = ready_directory(&info, &case.project["location_id"]);
    let path = format!("Plates/{FILE_NAME}");
    let key = format!("{directory}/{path}");
    storage
        .s3
        .delete_object()
        .bucket(&storage.bucket)
        .key(&key)
        .send()
        .await
        .unwrap();
    let scan = response_json(review(&case, SCAN, json!({})).await, 200).await;
    let restore = approval(&scan, "missing", &path);
    let (response, ()) = tokio::join!(review(&case, APPLY, restore), async {
        tokio::time::timeout(Duration::from_secs(10), reading.notified())
            .await
            .unwrap();
        case.move_to(case.writer, &case.project, &case.archive, 200)
            .await;
        resume.notify_one();
    });
    response_json(response, 409).await;
    let missing = storage
        .s3
        .get_object()
        .bucket(&storage.bucket)
        .key(key)
        .send()
        .await
        .unwrap_err();
    assert!(
        missing
            .as_service_error()
            .is_some_and(|e| e.is_no_such_key())
    );
    task.abort();
}
