use super::revisions::{Library, file, upload, uuid};
use super::*;
use reqwest::Method;

const PRIVATE: &str = "Private permission letter 42";

pub(super) fn selection(location: Uuid) -> Value {
    let initial = Uuid::new_v4();
    json!({
        "import_id":Uuid::new_v4(),"location_id":location,
        "destination":{"type":"new","initial_entry_id":initial,"title":"Assembly"},
        "entries":[
            {"id":initial,"target":{"type":"initial_model"},
             "attribution":{"creator":"A","license":"My terms"}},
            {"id":Uuid::new_v4(),"target":{"type":"initial_model"},
             "attribution":{"creator":"B","profile_author":"C","license":"Personal use",
                "license_url":"https://example.org/terms","source_url":SOURCE}}
        ]
    })
}

pub(super) async fn submit(api: &Api, writer: Uuid, plan: &Value, status: u16) -> Value {
    let form = Form::new()
        .text("plan", plan.to_string())
        .part(
            uuid(&plan["entries"][0]["id"]).to_string(),
            Part::bytes(b"CAD".to_vec()).file_name("part.step"),
        )
        .part(
            uuid(&plan["entries"][1]["id"]).to_string(),
            Part::bytes(presentation::rich_fixture()).file_name("part.3mf"),
        );
    response_json(grouped::send(api, writer, form).await, status).await
}

async fn start(storage: &Rustfs) -> (Api, Uuid, Value) {
    let api = Api::start(storage.config()).await;
    let writer = Uuid::new_v4();
    let plan = selection(local::location(&api, writer).await);
    (api, writer, plan)
}

#[tokio::test]
async fn a_license_link_alone_labels_the_initial_save_without_becoming_license_text() {
    let storage = Rustfs::start().await;
    let (api, writer, mut plan) = start(&storage).await;
    let terms = "https://example.org/cad-terms";
    plan["entries"][0]["attribution"] = json!({"license_url": terms});
    let receipt = submit(&api, writer, &plan, 201).await;
    let case = open(api, writer, &receipt).await;
    let list = response_json(case.api.get("", Some(writer)).await, 200).await;
    assert_eq!(list["projects"][0]["license"], terms);
    assert_eq!(case.imported["license"], terms);
    assert_eq!(case.imported["source_url"], Value::Null);
    let history = case.files(writer).await;
    let initial = file(&history, &receipt["entries"][0]["file_id"]);
    let claims = &initial["revisions"][0]["attribution"]["user"];
    assert_eq!(claims, &json!({"license_url": terms}));

    let path = format!("/{}/project.json", case.id);
    let manifest = response_json(case.api.get(&path, Some(writer)).await, 200).await;
    // Retrying publication must reproduce the existing schema-v1 baseline.
    assert_eq!(manifest.get("license"), Some(&Value::Null));
    let entry = file(&manifest, &initial["id"]);
    assert_eq!(&entry["attribution"]["user"], claims);
    let snapshot = snapshot_export::snapshot(&case.api, case.id, writer).await;
    let path = format!("/{}/snapshots/{snapshot}", case.id);
    let captured = response_json(case.api.get(&path, Some(writer)).await, 200).await;
    assert_eq!(captured["license"], terms);
}

async fn import_for_retry(api: &Api, writer: Uuid, plan: &Value) -> (Uuid, Value) {
    let receipt = submit(api, writer, plan, 201).await;
    let list = response_json(api.get("", Some(writer)).await, 200).await;
    let projects = list["projects"].as_array().unwrap();
    assert_eq!(projects.len(), 1);
    let id = project_id(&projects[0]);
    assert_eq!(receipt["project_id"], json!(id));
    let status = working::status(api, id, writer).await;
    assert_eq!(status["ready"], true);
    (id, status)
}

// Simulate interruption between writing project.json and committing the receipt.
async fn forget_publication(api: &Api, id: Uuid) {
    owner_sql!(
        api.pool(),
        sqlx::query("delete from project_working_directories where project_id=$1").bind(id),
        execute
    )
    .unwrap();
}

#[tokio::test]
async fn retry_recovers_only_exact_published_license_variants_without_rewriting_them() {
    let storage = Rustfs::start().await;
    let (api, writer, mut plan) = start(&storage).await;
    let terms = "https://example.org/terms";
    plan["entries"][0]["attribution"] = json!({"license_url": terms});
    let (id, status) = import_for_retry(&api, writer, &plan).await;
    let directory = status["directory"].as_str().unwrap();
    let key = format!("{directory}/project.json");
    let original =
        String::from_utf8(working::object(&storage, directory, "project.json").await).unwrap();
    let interim = original.replacen("\"license\": null", &format!("\"license\": \"{terms}\""), 1);
    assert_ne!(interim, original);

    for (document, expected) in [
        (format!("{interim}\n"), 409),
        (interim, 200),
        (original, 200),
    ] {
        forget_publication(&api, id).await;
        overwrite_blob(&storage, &key, document.clone().into_bytes().into()).await;
        api.prepare_directory(id, writer, expected).await;
        assert_eq!(
            working::object(&storage, directory, "project.json").await,
            document.as_bytes()
        );
        let after = working::status(&api, id, writer).await;
        assert_eq!(after["generation"], status["generation"]);
        assert_eq!(after["ready"], expected == 200);
        if expected == 200 {
            let response = api.get(&format!("/{id}/project.json"), Some(writer)).await;
            assert_eq!(response.bytes().await.unwrap(), document.as_bytes());
        }
    }
}

#[tokio::test]
async fn retry_never_accepts_a_url_in_place_of_license_text() {
    let storage = Rustfs::start().await;
    let (api, writer, mut plan) = start(&storage).await;
    let terms = "https://example.org/terms";
    plan["entries"][0]["attribution"]["license_url"] = json!(terms);
    let (id, status) = import_for_retry(&api, writer, &plan).await;
    let directory = status["directory"].as_str().unwrap();
    let original =
        String::from_utf8(working::object(&storage, directory, "project.json").await).unwrap();
    let changed = original.replacen("My terms", terms, 1);
    assert_ne!(changed, original);
    forget_publication(&api, id).await;
    let key = format!("{directory}/project.json");
    overwrite_blob(&storage, &key, changed.into_bytes().into()).await;
    api.prepare_directory(id, writer, 409).await;
    assert_eq!(working::status(&api, id, writer).await["ready"], false);
}

#[tokio::test]
async fn license_text_keeps_precedence_and_other_files_never_supply_the_summary() {
    let storage = Rustfs::start().await;
    let (api, writer, mut plan) = start(&storage).await;
    plan["entries"][0]["attribution"] = json!({});
    submit(&api, writer, &plan, 201).await;
    let list = response_json(api.get("", Some(writer)).await, 200).await;
    assert_eq!(list["projects"][0].get("license"), Some(&Value::Null));

    for (text, expected) in [(Some("My terms"), "My terms"), (None, "Embedded license")] {
        let mut plan = selection(local::location(&api, writer).await);
        plan["destination"]["initial_entry_id"] = plan["entries"][1]["id"].clone();
        plan["entries"][1]["attribution"]["license"] = json!(text);
        let receipt = submit(&api, writer, &plan, 201).await;
        let path = format!("/{}", uuid(&receipt["project_id"]));
        let detail = response_json(api.get(&path, Some(writer)).await, 200).await;
        assert_eq!(detail["license"], expected);
    }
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

// Simulate a revision saved before usage reviews were retired. No client
// request should create, expose, copy, or depend on this private record.
pub(super) async fn legacy_review(case: &Library, revision: &Value) {
    let revision = uuid(revision);
    let review = Uuid::new_v4();
    let uses = json!({
        "managed_storage": "allowed", "editable_copy": "allowed",
        "remix": "restricted", "restore": "restricted", "zip_export": "restricted"
    });
    let evidence = json!({"granted_by": "Designer", "reference": PRIVATE});
    owner_sql!(case.api.pool(), |pool| {
        let mut tx = pool.begin().await.unwrap();
        sqlx::query(
            "insert into project_usage_reviews (id,profile_id,location_id,basis,uses,evidence)
             select $1,$2,location_id,'permission',$3,$4 from projects where id=$5",
        )
        .bind(review)
        .bind(case.writer)
        .bind(sqlx::types::Json(uses))
        .bind(sqlx::types::Json(evidence))
        .bind(case.id)
        .execute(&mut *tx)
        .await
        .unwrap();
        let attached: Uuid = sqlx::query_scalar(
            "update project_revision_credits set review_id=$1 where revision_id=$2 returning revision_id",
        ).bind(review).bind(revision).fetch_one(&mut *tx).await.unwrap();
        assert_eq!(attached, revision);
        tx.commit().await.unwrap();
    });
}

#[tokio::test]
async fn legacy_reviews_do_not_block_edits_exports_or_restores_or_leak_private_evidence() {
    let storage = Rustfs::start().await;
    let (api, writer, plan) = start(&storage).await;
    let receipt = submit(&api, writer, &plan, 201).await;
    let case = open(api, writer, &receipt).await;
    let profile = &receipt["entries"][1];
    legacy_review(&case, &profile["revision_id"]).await;
    let history = case.files(writer).await;
    let revision = &file(&history, &profile["file_id"])["revisions"][0];
    let credit = &revision["attribution"];
    assert_eq!(credit["user"], plan["entries"][1]["attribution"]);
    assert_eq!(credit["embedded"]["creator"], "Embedded designer");
    assert_eq!(credit["embedded"]["license"], "Embedded license");
    assert_eq!(credit["method"], "device");
    assert!(credit["acquired_at"].is_string());
    assert!(revision.get("permissions").is_none());
    assert!(!history.to_string().contains(PRIVATE)); // allow-text-assert: private review evidence
    case.save(
        upload(
            Uuid::new_v4(),
            "edit.3mf",
            &fixture(),
            Some(uuid(&revision["id"])),
        ),
        201,
    )
    .await;
    let derived = upload(Uuid::new_v4(), "part.stl", b"mesh", None).text(
        "derivation",
        json!({"revision_ids":[revision["id"]]}).to_string(),
    );
    case.save(derived, 201).await;
    assert_eq!(
        working::status(&case.api, case.id, writer).await["ready"],
        true
    );
    let id = snapshot_export::snapshot(&case.api, case.id, writer).await;
    let path = format!("/{}/snapshots/{id}", case.id);
    let reader = lineage::add_reader(&case).await;
    let snapshot = response_json(case.api.get(&path, Some(reader)).await, 200).await;
    assert_eq!(snapshot["dependencies"][0]["attribution"], *credit);
    assert!(snapshot.get("zip_export").is_none() && snapshot.get("restore").is_none());
    assert!(!snapshot.to_string().contains(PRIVATE)); // allow-text-assert: private review evidence
    let response = case
        .api
        .get(&format!("{path}/download"), Some(reader))
        .await;
    let (manifest, _) = snapshot_export::unpack(response).await;
    assert_eq!(manifest["dependencies"][0]["attribution"], *credit);
    assert!(!manifest.to_string().contains(PRIVATE)); // allow-text-assert: private review evidence
    let request = case.json_request(writer, Method::POST, &format!("snapshots/{id}/restore"),
        json!({"request_id":Uuid::new_v4(),"location_revision":case.imported["location_revision"],"title":"Copy"}));
    let copy = response_json(request.send().await.unwrap(), 201).await;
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
    let links: i64 = owner_sql!(
        case.api.pool(),
        sqlx::query_scalar("select count(review_id) from project_revision_credits"),
        fetch_one
    )
    .unwrap();
    assert_eq!(links, 1);
}

#[tokio::test]
async fn older_import_fields_only_identify_retries_and_never_create_new_evidence() {
    let storage = Rustfs::start().await;
    let (api, writer, mut plan) = start(&storage).await;
    plan["storage_basis"] = json!("reviewed");
    for entry in plan["entries"].as_array_mut().unwrap() {
        entry["permission"] = json!({"basis":"permission",
            "evidence":{"granted_by":"Artist","reference":PRIVATE},
            "uses":{"managed_storage":"allowed","editable_copy":"allowed","remix":"restricted"}});
    }
    let receipt = submit(&api, writer, &plan, 201).await;
    assert_eq!(submit(&api, writer, &plan, 200).await, receipt);
    plan["entries"][1]["permission"]["evidence"]["reference"] = json!("different letter");
    submit(&api, writer, &plan, 409).await;
    let case = open(api, writer, &receipt).await;
    let revision = uuid(&receipt["entries"][0]["revision_id"]);
    let retired = case.json_request(writer, Method::PUT, &format!("revisions/{revision}/permission"),
        json!({"location_revision":case.imported["location_revision"],"permission":plan["entries"][0]["permission"]}))
        .header("X-Prism3D-Upload","1").header("X-Prism3D-Import-Scope",writer.to_string())
        .send().await.unwrap();
    assert_eq!(retired.status(), 404);
    let count: i64 = owner_sql!(
        case.api.pool(),
        sqlx::query_scalar("select count(*) from project_usage_reviews"),
        fetch_one
    )
    .unwrap();
    assert_eq!(count, 0);
}

#[tokio::test]
async fn invalid_credit_on_the_last_entry_still_stores_nothing() {
    let storage = Rustfs::start().await;
    let (api, writer, mut plan) = start(&storage).await;
    for invalid in [
        json!({"license_url":"https://user:password@example.org/"}),
        json!({"license":" "}),
        json!({"creator":"x".repeat(4097)}),
    ] {
        plan["entries"][1]["attribution"] = invalid;
        submit(&api, writer, &plan, 422).await;
    }
    let objects = storage
        .s3
        .list_objects_v2()
        .bucket(&storage.bucket)
        .send()
        .await
        .unwrap();
    assert!(objects.contents().is_empty());
    assert_eq!(
        response_json(api.get("", Some(writer)).await, 200).await["projects"],
        json!([])
    );
}

#[tokio::test]
async fn a_legacy_review_does_not_prevent_a_writer_from_moving_a_project() {
    let storage = Rustfs::start().await;
    let case = moves::LibraryMove::start(&storage, &storage.server.endpoint).await;
    let revision = uuid(&case.project["revision_id"]);
    let review = Uuid::new_v4();
    owner_sql!(case.api.pool(), |pool| {
        let mut tx = pool.begin().await.unwrap();
        sqlx::query(
            "insert into project_usage_reviews (id,profile_id,location_id,basis,uses)
             values ($1,$2,$3,'own_design','{\"managed_storage\":\"allowed\",\"editable_copy\":\"allowed\"}')",
        ).bind(review).bind(case.writer).bind(uuid(&case.project["location_id"]))
            .execute(&mut *tx).await.unwrap();
        let attached: Uuid = sqlx::query_scalar(
            "update project_revision_credits set review_id=$1 where revision_id=$2 returning revision_id",
        ).bind(review).bind(revision).fetch_one(&mut *tx).await.unwrap();
        assert_eq!(attached, revision);
        tx.commit().await.unwrap();
    });
    let moved = case
        .move_to(case.writer, &case.project, &case.archive, 200)
        .await;
    assert_eq!(moved["location_id"], case.archive);
    originals::assert_bytes(&case.api, case.writer, &moved, &fixture()).await;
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
    assert_eq!(history[1]["id"], sibling["revision_id"]);
    assert_eq!(history[1]["attribution"]["user"], json!({}));
    let updated = &history[2];
    assert_eq!(updated["id"], saved["revision_id"]);
    assert_eq!(updated["parent_revision_id"], root["revision_id"]);
    assert_eq!(updated["origin"], "parent");
    assert_eq!(updated["attribution"]["method"], "device");
    assert_eq!(updated["attribution"]["user"], json!({"source_url":url}));
    assert_eq!(updated["attribution"]["embedded"], json!({}));
    let detail = case.api.get(&format!("/{}", case.id), Some(writer)).await;
    assert_eq!(response_json(detail, 200).await, case.imported);
}
