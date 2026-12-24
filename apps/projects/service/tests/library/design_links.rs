use super::revisions::{Library, upload, uuid};
use super::*;
use reqwest::Method;

fn design(title: &str, target: &Value) -> Value {
    json!({
        "request_id": Uuid::new_v4(), "details": {"title": title, "notes": "My notes"},
        "target": target
    })
}

fn item(receipt: &Value, title: &str, status: &str, target: &Value) -> Value {
    json!({
        "id": uuid(&receipt["id"]), "status": status, "target": target,
        "details": {
            "title": title, "notes": "My notes", "source_url": null, "priority": "normal",
            "stage": "idea", "printer_type": null, "material": null
        }
    })
}

#[tokio::test]
async fn shared_projects_have_private_experiments_that_resume_the_chosen_revision() {
    let storage = Rustfs::start().await;
    let case = Library::start(&storage).await;
    let api = &case.api;
    let reader = lineage::add_reader(&case).await;
    assert_eq!(api.queue(case.writer).await["items"], json!([]));
    let saved = case
        .save(upload(Uuid::new_v4(), "fit.step", b"v1", None), 201)
        .await;
    assert_eq!(api.queue(case.writer).await["items"], json!([]));

    let project = json!({"project_id": case.id});
    let writer = api
        .create_design(case.writer, &design("Writer", &project), 201)
        .await;
    assert_eq!(api.queue(reader).await["items"], json!([]));
    let revision = uuid(&saved["revision_id"]);
    let target = json!({"project_id": case.id, "revision_id": revision});
    let first = design("Tall", &target);
    let tall = api.create_design(reader, &first, 201).await;
    assert_eq!(api.create_design(reader, &first, 200).await, tall);
    let wide = api
        .create_design(reader, &design("Wide", &target), 201)
        .await;
    assert_ne!(tall, wide);

    let aside = json!({"action": "set_aside", "id": tall["id"]});
    api.change_design(reader, aside, 200).await;
    let edit = upload(Uuid::new_v4(), "fit.step", b"v2", Some(revision));
    let next = case.save(edit, 201).await;
    assert_ne!(next["revision_id"], saved["revision_id"]);
    let resume = json!({"action": "resume", "id": tall["id"]});
    api.change_design(reader, resume, 200).await;

    let mine = api.queue(reader).await;
    let items = mine["items"].as_array().unwrap();
    assert_eq!(items.len(), 2);
    for (receipt, title) in [(tall, "Tall"), (wide, "Wide")] {
        let expected = item(&receipt, title, "active", &target);
        assert!(items.contains(&expected), "missing {expected} in {mine}");
    }
    assert_eq!(
        api.queue(case.writer).await["items"],
        json!([item(&writer, "Writer", "active", &project)])
    );
}

async fn snapshot(case: &Library, history: &Value) -> Uuid {
    let body = json!({
        "request_id": Uuid::new_v4(), "generation": history["generation"],
        "name": "First release", "release": true
    });
    let request = case.json_request(case.writer, Method::POST, "snapshots", body);
    uuid(&response_json(request.send().await.unwrap(), 201).await["id"])
}

#[tokio::test]
async fn linking_unlinking_and_removing_an_idea_leave_library_intact() {
    let storage = Rustfs::start().await;
    let case = Library::start(&storage).await;
    let api = &case.api;
    let reader = lineage::add_reader(&case).await;
    let history = case.files(case.writer).await;
    let model = uuid(&history["models"][0]["id"]);
    let snapshot = snapshot(&case, &history).await;
    let path = format!("/{}/snapshots/{snapshot}", case.id);
    let before = response_json(api.get(&path, Some(reader)).await, 200).await;
    let idea =
        json!({"request_id": Uuid::new_v4(), "details": {"title":"Fit", "notes":"My notes"}});
    let added = api.create_design(reader, &idea, 201).await;
    for target in [
        json!({"project_id": case.id, "model_id": model}),
        Value::Null,
        json!({"project_id": case.id, "snapshot_id": snapshot}),
    ] {
        let link = json!({"action": "link", "id": added["id"], "target": target});
        let receipt = api.change_design(reader, link, 200).await;
        assert_eq!(
            api.queue(reader).await,
            json!({
                "scope": reader,
                "revision": uuid(&receipt["revision"]),
                "items": [item(&added, "Fit", "active", &target)]
            })
        );
    }
    let remove = json!({"action": "remove", "id": added["id"]});
    api.change_design(reader, remove, 200).await;
    assert_eq!(api.queue(reader).await["items"], json!([]));
    assert_eq!(case.files(reader).await, history);
    assert_eq!(
        response_json(api.get(&path, Some(reader)).await, 200).await,
        before
    );
    originals::assert_bytes(api, reader, &case.imported, &fixture()).await;
}

#[tokio::test]
async fn adding_and_relinking_require_one_accessible_project_and_matching_target() {
    let storage = Rustfs::start().await;
    let case = Library::start(&storage).await;
    let api = &case.api;
    let writer = case.writer;
    let history = case.files(writer).await;
    let model = uuid(&history["models"][0]["id"]);
    let revision = uuid(&case.imported["revision_id"]);
    let snapshot = snapshot(&case, &history).await;
    let import = form(Uuid::new_v4(), "Other", SOURCE, fixture());
    let other = project_id(&response_json(api.import(writer, import).await, 201).await);
    let project = json!({"project_id": case.id});
    let added = api
        .create_design(writer, &design("Mine", &project), 201)
        .await;
    let before = api.queue(writer).await;
    let reject = async |target: Value, status| {
        api.create_design(writer, &design("Wrong", &target), status)
            .await;
        let link = json!({"action": "link", "id": added["id"], "target": target});
        api.change_design(writer, link, status).await;
    };
    reject(json!({"project_id": Uuid::new_v4()}), 404).await;
    let private = form(Uuid::new_v4(), "Private", SOURCE, fixture());
    let hidden = response_json(api.import(Uuid::new_v4(), private).await, 201).await;
    reject(json!({"project_id": hidden["id"]}), 404).await;
    for (field, id) in [
        ("model_id", model),
        ("revision_id", revision),
        ("snapshot_id", snapshot),
    ] {
        reject(json!({"project_id": other, (field): id}), 404).await;
        reject(json!({"project_id": case.id, (field): Uuid::new_v4()}), 404).await;
    }
    for target in [
        json!({"project_id": case.id, "model_id": model, "revision_id": revision}),
        json!({"project_id": case.id, "model_id": model, "snapshot_id": snapshot}),
        json!({"project_id": case.id, "revision_id": revision, "snapshot_id": snapshot}),
    ] {
        reject(target, 422).await;
    }
    assert_eq!(api.queue(writer).await, before);
}

#[tokio::test]
async fn revoked_access_hides_the_whole_target_and_blocks_resume_and_reopen() {
    let storage = Rustfs::start().await;
    let case = Library::start(&storage).await;
    let api = &case.api;
    let reader = lineage::add_reader(&case).await;
    let target = json!({"project_id": case.id, "revision_id": case.imported["revision_id"]});
    let paused = api
        .create_design(reader, &design("Paused", &target), 201)
        .await;
    let project = json!({"project_id": case.id});
    let done = api
        .create_design(reader, &design("Done", &project), 201)
        .await;
    let aside = json!({"action": "set_aside", "id": paused["id"]});
    let complete = json!({"action": "complete", "id": done["id"]});
    api.change_design(reader, aside, 200).await;
    api.change_design(reader, complete, 200).await;
    owner_sql!(
        api.pool(),
        sqlx::query("delete from project_members where project_id=$1 and profile_id=$2")
            .bind(case.id)
            .bind(reader),
        execute
    )
    .unwrap();

    let redacted = api.queue(reader).await;
    let unavailable = json!({"unavailable": true});
    let items = redacted["items"].as_array().unwrap();
    assert_eq!(items.len(), 2);
    assert!(items.contains(&item(&paused, "Paused", "set_aside", &unavailable)));
    assert!(items.contains(&item(&done, "Done", "completed", &unavailable)));
    api.create_design(reader, &design("New", &target), 404)
        .await;
    for (action, receipt) in [("resume", paused), ("reopen", done)] {
        let change_request = json!({"action": action, "id": receipt["id"]});
        let error = api
            .change_design(reader, change_request, 404)
            .await
            .to_string();
        for field in ["id", "revision_id", "title", "source_url", "file_name"] {
            assert!(
                !error.contains(case.imported[field].as_str().unwrap()),
                "{error}"
            );
        }
    }
    assert_eq!(api.queue(reader).await, redacted);
}

#[tokio::test]
async fn resume_cannot_pass_a_revocation_already_in_progress() {
    let storage = Rustfs::start().await;
    let case = Library::start(&storage).await;
    let api = &case.api;
    let reader = lineage::add_reader(&case).await;
    let request = design("Hinge", &json!({"project_id":case.id}));
    let receipt = api.create_design(reader, &request, 201).await;
    let aside = json!({"action":"set_aside","id":receipt["id"]});
    let version = api.change_design(reader, aside, 200).await;
    let body =
        json!({"revision":version["revision"],"change":{"action":"resume","id":receipt["id"]}});
    let delete = "delete from project_members where project_id=$1 and profile_id=$2";
    let Some(pool) = api.pool().postgres() else {
        let mut revoke = api
            .pool()
            .sqlite()
            .unwrap()
            .begin_with("BEGIN IMMEDIATE")
            .await
            .unwrap();
        sqlx::query(delete)
            .bind(case.id)
            .bind(reader)
            .execute(&mut *revoke)
            .await
            .unwrap();
        response_json(
            api.designs(reader, Method::PUT)
                .json(&body)
                .send()
                .await
                .unwrap(),
            500,
        )
        .await;
        revoke.commit().await.unwrap();
        response_json(
            api.designs(reader, Method::PUT)
                .json(&body)
                .send()
                .await
                .unwrap(),
            404,
        )
        .await;
        assert_eq!(api.queue(reader).await["items"][0]["status"], "set_aside");
        return;
    };
    let mut revoke = pool.begin().await.unwrap();
    sqlx::query(delete)
        .bind(case.id)
        .bind(reader)
        .execute(&mut *revoke)
        .await
        .unwrap();
    let resume = tokio::spawn(api.designs(reader, Method::PUT).json(&body).send());
    // Observe the waiter on the blocking connection, in one bounded round trip.
    sqlx::query(
        "do $wait$
         declare deadline timestamptz := clock_timestamp() + interval '5 seconds';
         begin
             loop
                 perform pg_stat_clear_snapshot();
                 exit when exists (select from pg_stat_activity
                    where datname=current_database() and wait_event_type='Lock'
                      and pg_backend_pid()=any(pg_blocking_pids(pid)));
                 if clock_timestamp() >= deadline then
                     raise exception 'resume did not wait for membership revocation';
                 end if;
                 perform pg_sleep(0.01);
             end loop;
         end; $wait$",
    )
    .execute(&mut *revoke)
    .await
    .unwrap();
    revoke.commit().await.unwrap();
    response_json(resume.await.unwrap().unwrap(), 404).await;
    assert_eq!(api.queue(reader).await["items"][0]["status"], "set_aside");
}
