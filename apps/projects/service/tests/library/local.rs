use super::revisions::{Library, uuid};
use super::*;
use sha2::{Digest, Sha256};

const STEP: &[u8] = b"ISO-10303-21;\nHEADER;\nENDSEC;\nDATA;\nENDSEC;\nEND-ISO-10303-21;\n";
pub(super) const SCOPE: &str = "X-Prism3D-Import-Scope";

pub(super) async fn location(api: &Api, profile: Uuid) -> Uuid {
    uuid(&settings::read(api, profile).await["locations"][0]["id"])
}

pub(super) fn upload(id: Uuid, destination: Uuid, name: &str, bytes: &[u8]) -> Form {
    Form::new()
        .text("import_id", id.to_string())
        .text("location_id", destination.to_string())
        .text("storage_basis", "own_design")
        .part(
            "file",
            Part::bytes(bytes.to_vec()).file_name(name.to_owned()),
        )
}

fn request(api: &Api, profile: Uuid, form: Form) -> reqwest::RequestBuilder {
    api.client
        .post(format!("{}/local", api.endpoint))
        .header("X-Prism3D-Profile", profile.to_string())
        .header("X-Prism3D-Upload", "1")
        .multipart(form)
}

pub(super) async fn send(api: &Api, profile: Uuid, form: Form) -> Response {
    request(api, profile, form)
        .header(SCOPE, profile.to_string())
        .send()
        .await
        .unwrap()
}

#[tokio::test]
async fn a_step_file_starts_a_private_project_without_a_listing_or_a_3mf() {
    let storage = Rustfs::start().await;
    let api = Api::start(storage.config()).await;
    let writer = Uuid::new_v4();
    let dest = location(&api, writer).await;
    let form = upload(Uuid::new_v4(), dest, "Bracket.STEP", STEP);
    let project = response_json(send(&api, writer, form).await, 201).await;
    let id = project_id(&project);
    assert_eq!(project["title"], "Bracket");
    assert_eq!(project["kind"], "exchange");
    assert_eq!(project.get("source_url"), Some(&Value::Null));
    assert!(project["creator"].is_null() && project["license"].is_null());
    assert!(project.get("details").is_none() && project.get("details_pending").is_none());
    assert_eq!(project["location_id"], dest.to_string());
    assert_eq!(project["file_count"], 1);
    assert_eq!(
        project["original"],
        json!({
            "file_name":"Bracket.STEP", "size":STEP.len(), "sha256":hex::encode(Sha256::digest(STEP))
        })
    );
    let detail = format!("/{id}");
    assert_eq!(
        response_json(api.get(&detail, Some(writer)).await, 200).await,
        project
    );
    let list = response_json(api.get("", Some(writer)).await, 200).await;
    assert_eq!(list["projects"], json!([project]));
    response_json(api.get(&format!("/{id}/cover"), Some(writer)).await, 404).await;
    let original = originals::download(&api, writer, &project).await;
    assert_eq!(
        original.headers()["content-type"],
        "application/octet-stream"
    );
    assert_eq!(original.headers()["x-content-type-options"], "nosniff");
    assert_eq!(original.bytes().await.unwrap(), STEP);
    response_json(
        originals::download(&api, Uuid::new_v4(), &project).await,
        404,
    )
    .await;
    let case = Library {
        api,
        writer,
        id,
        imported: project,
    };
    let history = case.files(writer).await;
    let file = &history["files"][0];
    assert_eq!(case.imported["file_id"], file["id"]);
    assert_eq!(file["kind"], "exchange");
    assert_eq!(file["model_id"], history["models"][0]["id"]);
    assert_eq!(file["revisions"][0]["origin"], "own_design");
    assert_eq!(file["revisions"][0]["id"], case.imported["revision_id"]);
    assert_eq!(case.api.queue(writer).await["items"], json!([]));
    let target = json!({"project_id": id, "revision_id": case.imported["revision_id"]});
    let experiment = json!({
        "request_id": Uuid::new_v4(),
        "details": {"title": "Try a deeper bracket"},
        "target": target
    });
    case.api.create_design(writer, &experiment, 201).await;
    assert_eq!(case.api.queue(writer).await["items"][0]["target"], target);
    let manifest = response_json(
        case.api
            .get(&format!("/{id}/project.json"), Some(writer))
            .await,
        200,
    )
    .await;
    assert_eq!(manifest.get("source_url"), Some(&Value::Null));
    assert_eq!(manifest["files"][0]["path"], "Models/Model 1/Bracket.STEP");
}

#[tokio::test]
async fn initial_representations_share_the_later_save_kind_and_keep_exact_originals() {
    let storage = Rustfs::start().await;
    let api = Api::start(storage.config()).await;
    let profile = Uuid::new_v4();
    let dest = location(&api, profile).await;
    for (name, kind) in [
        ("clip.stl", "mesh"),
        ("clip.OBJ", "mesh"),
        ("clip.FCStd", "source"),
        ("clip.f3d", "source"),
        ("clip.stp", "exchange"),
    ] {
        let bytes = b"opaque original";
        let form = upload(Uuid::new_v4(), dest, name, bytes)
            .text("title", "  Clip  ")
            .text("source_url", SOURCE)
            .text("creator", "A")
            .text("license", "Mine");
        let saved = response_json(send(&api, profile, form).await, 201).await;
        assert_eq!(saved["kind"], kind);
        assert_eq!(saved["title"], "Clip");
        assert_eq!(saved["source_url"], SOURCE);
        assert_eq!(saved["creator"], "A");
        assert_eq!(saved["license"], "Mine");
        assert_eq!(
            originals::download(&api, profile, &saved)
                .await
                .bytes()
                .await
                .unwrap(),
            bytes.as_slice()
        );
    }
    let bytes = fixture();
    let form = upload(Uuid::new_v4(), dest, FILE_NAME, &bytes);
    let saved = response_json(send(&api, profile, form).await, 201).await;
    assert_eq!(saved.get("source_url"), Some(&Value::Null));
    originals::assert_bytes(&api, profile, &saved, &bytes).await;
    let path = format!(
        "/{}/revisions/{}/download",
        project_id(&saved),
        uuid(&saved["revision_id"])
    );
    assert_roundtrip(api.get(&path, Some(profile)).await).await;
    let list = response_json(api.get("", Some(profile)).await, 200).await;
    assert_eq!(list["projects"].as_array().unwrap().len(), 6);
}

#[tokio::test]
async fn local_retries_bind_to_the_reviewed_selection_and_recover_without_an_upload() {
    let storage = Rustfs::start().await;
    let api = Api::start(storage.config()).await;
    let profile = Uuid::new_v4();
    let dest = location(&api, profile).await;
    let id = Uuid::new_v4();
    let selection = || upload(id, dest, "clip.step", STEP);
    let (a, b) = tokio::join!(
        send(&api, profile, selection()),
        send(&api, profile, selection())
    );
    let (created, replay) = if a.status() == 201 { (a, b) } else { (b, a) };
    let saved = response_json(created, 201).await;
    uuid(&saved["file_id"]);
    assert_eq!(response_json(replay, 200).await, saved);
    let retry = send(&api, profile, selection()).await;
    assert_eq!(response_json(retry, 200).await, saved);
    for changed in [
        selection().text("title", "Changed"),
        selection().text("license", "Changed"),
        upload(id, dest, "other.step", STEP),
        upload(id, dest, "clip.step", b"other"),
        upload(id, Uuid::new_v4(), "clip.step", STEP),
    ] {
        response_json(send(&api, profile, changed).await, 409).await;
    }
    let path = format!("/receipts/{id}");
    assert_eq!(
        response_json(api.get(&path, Some(profile)).await, 200).await,
        saved
    );
    response_json(api.get(&path, Some(Uuid::new_v4())).await, 404).await;
    response_json(api.get(&path, None).await, 401).await;
    response_json(
        api.import(profile, form(id, "Not the same", SOURCE, fixture()))
            .await,
        409,
    )
    .await;
    let legacy = Uuid::new_v4();
    let old = response_json(
        api.import(profile, form(legacy, "Legacy", SOURCE, fixture()))
            .await,
        201,
    )
    .await;
    let receipt = api.get(&format!("/receipts/{legacy}"), Some(profile)).await;
    assert_eq!(response_json(receipt, 200).await, old);
    response_json(
        send(&api, profile, upload(legacy, dest, "clip.step", STEP)).await,
        409,
    )
    .await;
    owner_sql!(
        api.pool(),
        sqlx::query("delete from project_members where project_id=$1").bind(project_id(&saved)),
        execute
    )
    .unwrap();
    response_json(api.get(&path, Some(profile)).await, 404).await;
    response_json(send(&api, profile, selection()).await, 404).await;
}

#[tokio::test]
async fn listing_checks_the_destination_before_decoding_a_corrupt_package() {
    let storage = Rustfs::start().await;
    let api = Api::start(storage.config()).await;
    let profile = Uuid::new_v4();
    let id = Uuid::new_v4();
    let invalid = |dest: Uuid| {
        form(id, "Clip", SOURCE, b"truncated".to_vec()).text("location_id", dest.to_string())
    };
    let stale = api.import(profile, invalid(Uuid::new_v4())).await;
    let conflict = response_json(stale, 409).await;
    assert!(conflict.get("code").is_none());
    let current = location(&api, profile).await;
    let rejected = response_json(api.import(profile, invalid(current)).await, 422).await;
    assert_eq!(rejected["code"], "invalid_file");
    response_json(
        api.get(&format!("/receipts/{id}"), Some(profile)).await,
        404,
    )
    .await;
}

#[tokio::test]
async fn committed_local_receipts_reject_changed_bytes_even_when_the_package_is_invalid() {
    let storage = Rustfs::start().await;
    let api = Api::start(storage.config()).await;
    let profile = Uuid::new_v4();
    let dest = location(&api, profile).await;
    let id = Uuid::new_v4();
    let selection = |bytes: &[u8]| upload(id, dest, "clip.3mf", bytes);
    let bytes = fixture();
    let saved = response_json(send(&api, profile, selection(&bytes)).await, 201).await;
    for changed in [&bytes[..8], &bytes[..0]] {
        let conflict = response_json(send(&api, profile, selection(changed)).await, 409).await;
        assert!(conflict.get("code").is_none());
    }
    assert_eq!(
        response_json(send(&api, profile, selection(&bytes)).await, 200).await,
        saved
    );
    let receipt = api.get(&format!("/receipts/{id}"), Some(profile)).await;
    assert_eq!(response_json(receipt, 200).await, saved);
}

#[tokio::test]
async fn a_corrupt_reused_part_blocks_publication_and_receipt_creation() {
    let storage = Rustfs::start().await;
    let api = Api::start(storage.config()).await;
    let writer = Uuid::new_v4();
    let destination = location(&api, writer).await;
    moves::corrupt_model(&storage).await;
    let id = Uuid::new_v4();
    let form = upload(id, destination, FILE_NAME, &fixture());
    response_json(send(&api, writer, form).await, 503).await;
    response_json(api.get(&format!("/receipts/{id}"), Some(writer)).await, 404).await;
    let list = response_json(api.get("", Some(writer)).await, 200).await;
    assert_eq!(list["projects"], json!([]));
}

#[tokio::test]
async fn retry_scope_distinguishes_a_missing_receipt_from_revoked_access_and_a_changed_session() {
    let storage = Rustfs::start().await;
    let api = Api::start(storage.config()).await;
    let profile = Uuid::new_v4();
    let other = Uuid::new_v4();
    let id = Uuid::new_v4();
    let lookup = |user: Uuid| {
        api.client
            .get(format!("{}/receipts/{id}", api.endpoint))
            .header("X-Prism3D-Profile", user.to_string())
            .header(SCOPE, profile.to_string())
            .send()
    };
    let missing = lookup(profile).await.unwrap();
    assert_eq!(missing.headers()[SCOPE], profile.to_string());
    response_json(missing, 404).await;
    response_json(lookup(other).await.unwrap(), 412).await;
    let import = |user: Uuid| {
        api.client
            .post(&api.endpoint)
            .header("X-Prism3D-Profile", user.to_string())
            .header("X-Prism3D-Upload", "1")
            .header(SCOPE, profile.to_string())
            .multipart(form(id, "Clip", SOURCE, fixture()))
            .send()
    };
    response_json(import(other).await.unwrap(), 412).await;
    let saved = response_json(import(profile).await.unwrap(), 201).await;
    assert_eq!(
        response_json(lookup(profile).await.unwrap(), 200).await,
        saved
    );
    owner_sql!(
        api.pool(),
        sqlx::query("delete from project_members where project_id=$1").bind(project_id(&saved)),
        execute
    )
    .unwrap();
    let hidden = lookup(profile).await.unwrap();
    assert!(!hidden.headers().contains_key(SCOPE));
    response_json(hidden, 404).await;
}

#[tokio::test]
async fn the_import_scope_is_a_precondition_not_authentication_or_an_upload_header() {
    let api = Api::start(Config::default()).await;
    let profile = Uuid::new_v4();
    let select = || upload(Uuid::new_v4(), Uuid::new_v4(), "clip.obj", b"mesh");
    let listing = api.get("", Some(profile)).await;
    assert_eq!(
        listing.headers().get(SCOPE).and_then(|h| h.to_str().ok()),
        Some(profile.to_string().as_str())
    );
    let anonymous = api
        .client
        .post(format!("{}/local", api.endpoint))
        .header(SCOPE, profile.to_string())
        .header("X-Prism3D-Upload", "1")
        .multipart(select())
        .send()
        .await
        .unwrap();
    response_json(anonymous, 401).await;
    let missing_header = api
        .client
        .post(format!("{}/local", api.endpoint))
        .header("X-Prism3D-Profile", profile.to_string())
        .header(SCOPE, profile.to_string())
        .multipart(select())
        .send()
        .await
        .unwrap();
    response_json(missing_header, 403).await;
    let malformed = api
        .client
        .post(format!("{}/local", api.endpoint))
        .header("X-Prism3D-Profile", profile.to_string())
        .header(SCOPE, profile.to_string())
        .header("X-Prism3D-Upload", "1")
        .body("not multipart")
        .send()
        .await
        .unwrap();
    response_json(malformed, 400).await;
    for request in [
        request(&api, profile, select()),
        request(&api, profile, select()).header(SCOPE, Uuid::new_v4().to_string()),
        request(&api, profile, select())
            .header(SCOPE, profile.to_string())
            .header(SCOPE, profile.to_string()),
    ] {
        response_json(request.send().await.unwrap(), 412).await;
    }
}

#[tokio::test]
async fn too_many_3mf_parts_reports_an_unpacking_limit_without_committing_the_import() {
    let storage = Rustfs::start().await;
    let api = Api::start(storage.config()).await;
    let profile = Uuid::new_v4();
    let id = Uuid::new_v4();
    let destination = location(&api, profile).await;
    // Cross the 2,048-entry boundary with a small archive, not a large upload.
    let mut zip = ZipWriter::new_append(Cursor::new(fixture())).unwrap();
    for index in PARTS.len()..2049 {
        zip.start_file(
            format!("Metadata/{index}.txt"),
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored),
        )
        .unwrap();
    }
    let archive = zip.finish().unwrap().into_inner();
    let request = upload(id, destination, FILE_NAME, &archive);
    let rejected = response_json(send(&api, profile, request).await, 413).await;
    assert_eq!(
        rejected["error"],
        "This 3MF exceeds the unpacking limit for expanded data or parts. Try re-exporting the model."
    );
    response_json(
        api.get(&format!("/receipts/{id}"), Some(profile)).await,
        404,
    )
    .await;
    assert_eq!(
        response_json(api.get("", Some(profile)).await, 200).await["projects"],
        json!([])
    );
}

#[tokio::test]
async fn a_large_3mf_round_trips_without_a_compressed_file_cutoff() {
    let storage = Rustfs::start().await;
    let api = Api::start(storage.config()).await;
    let profile = Uuid::new_v4();
    let location = location(&api, profile).await;
    let bytes = tokio::task::spawn_blocking(|| {
        let mut zip = ZipWriter::new_append(Cursor::new(fixture())).unwrap();
        zip.start_file(
            "Metadata/payload.bin",
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored),
        )
        .unwrap();
        for _ in 0..1024 {
            zip.write_all(&[7; 65536]).unwrap();
        }
        zip.finish().unwrap().into_inner()
    })
    .await
    .unwrap();
    assert!(bytes.len() > 64 * 1024 * 1024);
    let digest = Sha256::digest(&bytes);
    let form = Form::new()
        .text("import_id", Uuid::new_v4().to_string())
        .text("location_id", location.to_string())
        .part("file", Part::bytes(bytes).file_name(FILE_NAME));
    let saved = response_json(send(&api, profile, form).await, 201).await;
    assert_eq!(saved["original"]["sha256"], hex::encode(digest));
    let response = originals::download(&api, profile, &saved).await;
    assert_eq!(response.status(), 200);
    assert_eq!(Sha256::digest(response.bytes().await.unwrap()), digest);
}

#[tokio::test]
async fn a_local_file_without_an_ownership_claim_keeps_its_credit_and_receipt() {
    let storage = Rustfs::start().await;
    let api = Api::start(storage.config()).await;
    let profile = Uuid::new_v4();
    let dest = location(&api, profile).await;
    let id = Uuid::new_v4();
    let selected = || {
        Form::new()
            .text("import_id", id.to_string())
            .text("location_id", dest.to_string())
            .text("creator", "Ada")
            .part("file", Part::bytes(STEP.to_vec()).file_name("clip.step"))
    };
    let saved = response_json(send(&api, profile, selected()).await, 201).await;
    assert_eq!(
        response_json(send(&api, profile, selected()).await, 200).await,
        saved
    );
    response_json(
        send(
            &api,
            profile,
            selected().text("storage_basis", "own_design"),
        )
        .await,
        409,
    )
    .await;
    let path = format!("/{}/files", project_id(&saved));
    let files = response_json(api.get(&path, Some(profile)).await, 200).await;
    let revision = &files["files"][0]["revisions"][0];
    assert_eq!(revision["origin"], "attributed_import");
    assert_eq!(revision["attribution"]["user"], json!({"creator":"Ada"}));
    assert!(revision.get("permissions").is_none());
}

#[tokio::test]
async fn local_imports_require_an_explicit_destination_and_a_valid_design() {
    let storage = Rustfs::start().await;
    let api = Api::start(storage.config()).await;
    let profile = Uuid::new_v4();
    let dest = location(&api, profile).await;
    let id = Uuid::new_v4();
    let select = || upload(id, dest, "clip.obj", b"mesh");
    let base = || {
        Form::new()
            .text("import_id", id.to_string())
            .part("file", Part::text("mesh").file_name("clip.obj"))
    };
    for bad in [
        base(),
        base().text("storage_basis", "own_design"),
        base()
            .text("location_id", dest.to_string())
            .text("storage_basis", "downloaded"),
        select().text("source_url", "https://me:pass@example.com/file"),
        select().text("inbox", "folder"),
        select().text("search_title", "Unknown"),
        select().part("file", Part::text("other").file_name("other.stl")),
        upload(id, dest, "clip.step", b""),
        upload(id, dest, "clip.3mf", b"invalid"),
        upload(id, dest, "../clip.obj", b"mesh"),
        upload(id, dest, ".step", b"mesh"),
        upload(id, dest, "output.gcode", b"opaque"),
        upload(id, dest, "archive.zip", b"opaque"),
        upload(id, dest, "script.js", b"opaque"),
    ] {
        response_json(send(&api, profile, bad).await, 422).await;
    }
    response_json(
        send(
            &api,
            profile,
            upload(id, Uuid::new_v4(), "clip.obj", b"mesh"),
        )
        .await,
        409,
    )
    .await;
    response_json(api.import(profile, select()).await, 422).await;
    assert_eq!(
        response_json(api.get("", Some(profile)).await, 200).await["projects"],
        json!([])
    );
}
