use super::*;
use sha2::{Digest, Sha256};

pub(super) struct Library {
    pub(super) api: Api,
    pub(super) writer: Uuid,
    pub(super) id: Uuid,
    pub(super) imported: Value,
}

impl Library {
    pub(super) async fn start(storage: &Rustfs) -> Self {
        let api = Api::start(storage.config()).await;
        let writer = Uuid::new_v4();
        let upload = form(Uuid::new_v4(), "Desk bracket", SOURCE, fixture());
        let imported = response_json(api.import(writer, upload).await, 201).await;
        Self {
            api,
            writer,
            id: project_id(&imported),
            imported,
        }
    }

    pub(super) async fn files(&self, profile: Uuid) -> Value {
        let path = format!("/{}/files", self.id);
        response_json(self.api.get(&path, Some(profile)).await, 200).await
    }

    pub(super) fn post(&self, id: Uuid, form: Form) -> reqwest::RequestBuilder {
        self.api
            .project_request(reqwest::Method::POST, id, "files")
            .multipart(form)
    }

    pub(super) async fn save(&self, form: Form, status: u16) -> Value {
        let response = self
            .post(self.id, form)
            .header("X-Prism3D-Profile", self.writer.to_string())
            .header("X-Prism3D-Upload", "1")
            .send()
            .await
            .unwrap();
        response_json(response, status).await
    }
}

pub(super) fn uuid(value: &Value) -> Uuid {
    Uuid::parse_str(value.as_str().unwrap()).unwrap()
}

pub(super) fn upload(save_id: Uuid, name: &str, bytes: &[u8], parent: Option<Uuid>) -> Form {
    let form = Form::new().text("save_id", save_id.to_string()).part(
        "file",
        Part::bytes(bytes.to_vec()).file_name(name.to_owned()),
    );
    match parent {
        Some(id) => form.text("parent_revision_id", id.to_string()),
        None => form,
    }
}

pub(super) fn file<'a>(listing: &'a Value, id: &Value) -> &'a Value {
    listing["files"]
        .as_array()
        .unwrap()
        .iter()
        .find(|file| file["id"] == *id)
        .unwrap_or_else(|| panic!("missing file {id} in {listing}"))
}

fn assert_revision(
    revision: &Value,
    receipt: &Value,
    parent: Option<&Value>,
    profile: Uuid,
    name: &str,
    bytes: &[u8],
) {
    assert_eq!(uuid(&revision["id"]), uuid(&receipt["revision_id"]));
    let parent_id = parent.map(|save| &save["revision_id"]);
    assert_eq!(revision.get("parent_revision_id"), Some(&json!(parent_id)));
    assert_eq!(revision["file_name"], name);
    assert_eq!(revision["size"], bytes.len());
    assert_eq!(revision["sha256"], hex::encode(Sha256::digest(bytes)));
    assert_eq!(uuid(&revision["saved_by"]), profile);
    let timestamp = revision["saved_at"].as_str().unwrap();
    let layout = timestamp.replace(|c: char| c.is_ascii_digit(), "#");
    assert!(layout.starts_with("####-##-##T##:##:##"), "{timestamp}");
    if parent.is_some() {
        assert_eq!(revision["origin"], "parent");
    }
}

const CAD: &[u8] = b"\0CAD\xff\r\n";

#[tokio::test]
async fn identical_downloads_with_different_profile_links_start_separate_files() {
    let storage = Rustfs::start().await;
    let case = Library::start(&storage).await;
    let bytes = presentation::rich_fixture();
    let first = "https://Models.Example/listing?id=12#profileId-1";
    let second = "https://Models.Example/listing?id=12#profileId-2";
    let request = |id, url| upload(id, FILE_NAME, &bytes, None).text("source_url", url);
    let save_id = Uuid::new_v4();
    let a = case.save(request(save_id, first), 201).await;
    case.save(request(save_id, second), 409).await;
    let b = case.save(request(Uuid::new_v4(), second), 201).await;
    assert_ne!(a["file_id"], b["file_id"]);
    assert_ne!(a["revision_id"], b["revision_id"]);
    let history = case.files(case.writer).await;
    assert_eq!(history["files"].as_array().unwrap().len(), 3);
    for (saved, url) in [(&a, first), (&b, second)] {
        let revisions = &file(&history, &saved["file_id"])["revisions"];
        assert_eq!(revisions.as_array().unwrap().len(), 1);
        let revision = &revisions[0];
        assert_revision(revision, saved, None, case.writer, FILE_NAME, &bytes);
        assert_eq!(revision["origin"], "local_upload");
        let credit = &revision["attribution"];
        assert_eq!(credit["user"], json!({"source_url":url}));
        assert_eq!(credit["embedded"]["profile_title"], "Large and small");
        assert!(revision["permissions"].is_null());
    }
}

#[tokio::test]
async fn a_file_listing_must_be_one_credential_free_web_address_of_at_most_4096_bytes() {
    let storage = Rustfs::start().await;
    let case = Library::start(&storage).await;
    let before = case.files(case.writer).await;
    let save_id = Uuid::new_v4();
    let request = || upload(save_id, "part.step", CAD, None);
    let prefix = "http://models.example/";
    let limit = format!("{prefix}{}", "a".repeat(4096 - prefix.len()));
    for invalid in [
        request().text("source_url", ""),
        request().text("source_url", "file:///local.step"),
        request().text("source_url", "https://user:pass@example.org/"),
        request().text("source_url", "https://@example.org/"),
        request().text("source_url", "https://example.org/a b"),
        request().text("source_url", format!("{limit}a")),
        request()
            .text("source_url", SOURCE)
            .text("source_url", SOURCE),
        request().part("source_url", Part::text(SOURCE).file_name("link.txt")),
    ] {
        case.save(invalid, 422).await;
    }
    assert_eq!(case.files(case.writer).await, before);
    let saved = case
        .save(request().text("source_url", limit.clone()), 201)
        .await;
    let history = case.files(case.writer).await;
    let revision = &file(&history, &saved["file_id"])["revisions"][0];
    assert_eq!(revision["attribution"]["user"]["source_url"], limit);
}

#[tokio::test]
async fn distinct_files_share_bytes_but_keep_their_own_revision_trees() {
    let storage = Rustfs::start().await;
    let case = Library::start(&storage).await;
    let initial = case.files(case.writer).await;
    assert_eq!(case.imported["file_count"], 1);
    assert_eq!(case.imported["can_move"], true);
    assert_eq!(initial["files"].as_array().unwrap().len(), 1);
    let primary = &initial["files"][0];
    assert_eq!(primary["file_name"], FILE_NAME);
    assert_eq!(primary["kind"], "print");
    assert_eq!(primary["revisions"].as_array().unwrap().len(), 1);
    let root = &primary["revisions"][0];
    assert_eq!(root["origin"], "manual_import");
    assert_revision(
        root,
        &case.imported,
        None,
        case.writer,
        FILE_NAME,
        &fixture(),
    );

    let kinds = [
        ("part.FCStd", "source"),
        ("part.FCStd", "source"),
        ("export.step", "exchange"),
        ("mesh.stl", "mesh"),
        ("plate.gcode", "sliced"),
        ("notes.txt", "document"),
        ("preview.jpg", "image"),
        ("part.custom", "other"),
    ];
    let mut saved = Vec::new();
    for (name, _) in kinds {
        let save = upload(Uuid::new_v4(), name, CAD, None);
        saved.push(case.save(save, 201).await);
    }
    let listing = case.files(case.writer).await;
    let count = 1 + kinds.len();
    assert_eq!(listing["files"].as_array().unwrap().len(), count);
    assert_ne!(saved[0]["file_id"], saved[1]["file_id"]);
    assert_ne!(saved[0]["revision_id"], saved[1]["revision_id"]);
    for ((name, kind), receipt) in kinds.into_iter().zip(&saved) {
        let entry = file(&listing, &receipt["file_id"]);
        assert_eq!(entry["file_name"], name);
        assert_eq!(entry["kind"], kind);
        assert_eq!(entry["revisions"].as_array().unwrap().len(), 1);
        let root = &entry["revisions"][0];
        assert_eq!(root["origin"], "local_upload");
        assert_revision(root, receipt, None, case.writer, name, CAD);
    }
    let objects = storage
        .s3
        .list_objects_v2()
        .bucket(&storage.bucket)
        .prefix("parts/sha256/")
        .send()
        .await
        .unwrap();
    assert_eq!(objects.contents().len(), PARTS.len() + 1, "one new blob");
    let key = blob_key(CAD);
    assert!(objects.contents().iter().any(|o| o.key() == Some(&key)));

    assert_branches(&case, &saved[0]).await;
    assert_print_revision(&case, primary).await;
    let mut expected = case.imported.clone();
    expected["file_count"] = json!(count);
    let list = response_json(case.api.get("", Some(case.writer)).await, 200).await;
    assert_eq!(list["projects"], json!([expected]));
    let detail = case
        .api
        .get(&format!("/{}", case.id), Some(case.writer))
        .await;
    assert_eq!(response_json(detail, 200).await, expected);
}

async fn assert_branches(case: &Library, root: &Value) {
    let parent = Some(uuid(&root["revision_id"]));
    let save_id = Uuid::new_v4();
    let request = || upload(save_id, "wide.fcstd", b"wide", parent);
    let wide = case.save(request(), 201).await;
    let fork = upload(Uuid::new_v4(), "tall.FCStd", b"tall", parent);
    let tall = case.save(fork, 201).await;
    let next = upload(
        Uuid::new_v4(),
        "wider.FCStd",
        b"wider",
        Some(uuid(&wide["revision_id"])),
    );
    let wider = case.save(next, 201).await;
    assert_eq!(case.save(request(), 200).await, wide);
    assert_eq!(wide["file_id"], root["file_id"]);
    assert_eq!(tall["file_id"], root["file_id"]);
    assert_eq!(wider["file_id"], root["file_id"]);
    assert_ne!(wide["revision_id"], tall["revision_id"]);

    let listing = case.files(case.writer).await;
    let history = &file(&listing, &root["file_id"])["revisions"];
    assert_eq!(history.as_array().unwrap().len(), 4);
    for (revision, receipt, parent, name, bytes) in [
        (&history[0], root, None, "part.FCStd", CAD),
        (&history[1], &wide, Some(root), "wide.fcstd", b"wide"),
        (&history[2], &tall, Some(root), "tall.FCStd", b"tall"),
        (&history[3], &wider, Some(&wide), "wider.FCStd", b"wider"),
    ] {
        assert_revision(revision, receipt, parent, case.writer, name, bytes);
        let id = uuid(&receipt["revision_id"]);
        for route in ["original", "download"] {
            let path = format!("/{}/revisions/{id}/{route}", case.id);
            let response = case.api.get(&path, Some(case.writer)).await;
            assert_attachment(response, name, bytes).await;
        }
    }
}

async fn assert_attachment(response: Response, name: &str, bytes: &[u8]) {
    assert_eq!(response.status(), 200);
    let headers = response.headers();
    assert_eq!(headers["content-type"], "application/octet-stream");
    assert_eq!(headers["x-content-type-options"], "nosniff");
    assert_eq!(headers["cache-control"], "private, no-store");
    let disposition = headers["content-disposition"].to_str().unwrap();
    assert!(disposition.starts_with("attachment;"));
    assert!(disposition.contains(name), "{disposition}");
    assert_eq!(response.bytes().await.unwrap(), bytes);
}

async fn assert_print_revision(case: &Library, primary: &Value) {
    let mut zip = ZipWriter::new_append(Cursor::new(fixture())).unwrap();
    zip.set_comment("only the original has this comment")
        .unwrap();
    zip.start_file("Metadata/edit.config", SimpleFileOptions::default())
        .unwrap();
    zip.write_all(b"<edit/>").unwrap();
    let bytes = zip.finish().unwrap().into_inner();
    let parent = uuid(&case.imported["revision_id"]);
    let save = upload(Uuid::new_v4(), FILE_NAME, &bytes, Some(parent));
    let receipt = case.save(save, 201).await;
    assert_eq!(receipt["file_id"], primary["id"]);
    let listing = case.files(case.writer).await;
    let history = &file(&listing, &primary["id"])["revisions"];
    assert_eq!(history.as_array().unwrap().len(), 2);
    assert_eq!(history[0], primary["revisions"][0]);
    assert_revision(
        &history[1],
        &receipt,
        Some(&case.imported),
        case.writer,
        FILE_NAME,
        &bytes,
    );
    let path = format!("/{}/revisions/{}", case.id, uuid(&receipt["revision_id"]));
    let original = case
        .api
        .get(&format!("{path}/original"), Some(case.writer))
        .await;
    assert_eq!(original.status(), 200);
    assert_eq!(original.bytes().await.unwrap(), bytes);
    let rebuilt = case
        .api
        .get(&format!("{path}/download"), Some(case.writer))
        .await;
    assert_eq!(rebuilt.status(), 200);
    assert_eq!(rebuilt.headers()["content-type"], "model/3mf");
    let mut zip = ZipArchive::new(Cursor::new(rebuilt.bytes().await.unwrap())).unwrap();
    assert!(zip.comment().is_empty());
    let mut edit = String::new();
    zip.by_name("Metadata/edit.config")
        .unwrap()
        .read_to_string(&mut edit)
        .unwrap();
    assert_eq!(edit, "<edit/>");
    originals::assert_bytes(&case.api, case.writer, &case.imported, &fixture()).await;
}

#[tokio::test]
async fn concurrent_retries_publish_once_and_never_reassign_a_save_id() {
    let storage = Rustfs::start().await;
    let case = Library::start(&storage).await;
    let save_id = Uuid::new_v4();
    let submit = || {
        case.post(case.id, upload(save_id, "notes.txt", b"one", None))
            .header("X-Prism3D-Profile", case.writer.to_string())
            .header("X-Prism3D-Upload", "1")
            .send()
    };
    let (first, second) = tokio::join!(submit(), submit());
    let (first, second) = (first.unwrap(), second.unwrap());
    let (created, replay) = if first.status() == 201 {
        (first, second)
    } else {
        (second, first)
    };
    let receipt = response_json(created, 201).await;
    assert_eq!(response_json(replay, 200).await, receipt);
    for changed in [
        upload(save_id, "notes.txt", b"two", None),
        upload(save_id, "renamed.txt", b"one", None),
        upload(save_id, "notes.txt", b"one", None).text("source_url", SOURCE),
        upload(
            save_id,
            "notes.txt",
            b"one",
            Some(uuid(&receipt["revision_id"])),
        ),
    ] {
        case.save(changed, 409).await;
    }
    let history = case.files(case.writer).await;
    assert_eq!(history["files"].as_array().unwrap().len(), 2);
    assert_eq!(
        file(&history, &receipt["file_id"])["revisions"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

#[tokio::test]
async fn invalid_or_unauthorized_saves_leave_the_history_unchanged() {
    let storage = Rustfs::start().await;
    let case = Library::start(&storage).await;
    let save = || upload(Uuid::new_v4(), "part.FCStd", CAD, None);
    let root = case.save(save(), 201).await;
    let before = case.files(case.writer).await;
    let parent = uuid(&root["revision_id"]);
    let other = form(Uuid::new_v4(), "Second", SOURCE, fixture());
    let other = response_json(case.api.import(case.writer, other).await, 201).await;
    let wrong = uuid(&other["revision_id"]);
    for id in [wrong, Uuid::new_v4()] {
        let request = upload(Uuid::new_v4(), FILE_NAME, &fixture(), Some(id));
        case.save(request, 404).await;
    }
    for name in [
        ".hidden.step",
        "../part.step",
        "dir/part.step",
        "dir\\part.step",
    ] {
        case.save(upload(Uuid::new_v4(), name, CAD, None), 422)
            .await;
    }
    let save_id = Uuid::new_v4();
    for invalid in [
        upload(save_id, "empty.step", b"", None),
        upload(save_id, "part.step", CAD, Some(parent)),
        upload(save_id, "bad.3MF", CAD, None),
        upload(
            save_id,
            FILE_NAME,
            CAD,
            Some(uuid(&case.imported["revision_id"])),
        ),
        Form::new().text("save_id", save_id.to_string()),
        Form::new().part("file", Part::bytes(CAD).file_name("part.FCStd")),
        Form::new()
            .text("save_id", "bad")
            .part("file", Part::bytes(CAD).file_name("part.FCStd")),
        save().text("parent_revision_id", "bad"),
        save().text("save_id", save_id.to_string()),
        save().part("file", Part::bytes(CAD).file_name("second.FCStd")),
        save().text("unknown", "value"),
    ] {
        case.save(invalid, 422).await;
    }
    assert_access(&case, parent, project_id(&other)).await;
    assert_eq!(case.files(case.writer).await, before);
    case.save(upload(save_id, "fixed.FCStd", CAD, Some(parent)), 201)
        .await;
}

async fn assert_access(case: &Library, revision: Uuid, other: Uuid) {
    let reader = Uuid::new_v4();
    sqlx::query(
        "insert into project_members (project_id, profile_id, access) values ($1,$2,'read')",
    )
    .bind(case.id)
    .bind(reader)
    .execute(case.api.pool())
    .await
    .unwrap();
    let detail = case.api.get(&format!("/{}", case.id), Some(reader)).await;
    assert_eq!(response_json(detail, 200).await["can_move"], false);
    assert_eq!(case.files(reader).await, case.files(case.writer).await);
    let stranger = Uuid::new_v4();
    let unknown = Uuid::new_v4();
    let path = format!("/{}/files", case.id);
    response_json(case.api.get(&path, None).await, 401).await;
    response_json(case.api.get(&path, Some(stranger)).await, 404).await;
    let missing = case
        .api
        .get(&format!("/{unknown}/files"), Some(case.writer))
        .await;
    response_json(missing, 404).await;
    assert_private_downloads(case, revision, other, reader, stranger).await;
    assert_write_access(case, revision, reader, stranger, unknown).await;
}

async fn assert_private_downloads(
    case: &Library,
    revision: Uuid,
    other: Uuid,
    reader: Uuid,
    stranger: Uuid,
) {
    for route in ["download", "original"] {
        let path = format!("/{}/revisions/{revision}/{route}", case.id);
        response_json(case.api.get(&path, None).await, 401).await;
        response_json(case.api.get(&path, Some(stranger)).await, 404).await;
        let wrong = format!("/{other}/revisions/{revision}/{route}");
        response_json(case.api.get(&wrong, Some(case.writer)).await, 404).await;
        let response = case.api.get(&path, Some(reader)).await;
        assert_attachment(response, "part.FCStd", CAD).await;
    }
}

async fn assert_write_access(
    case: &Library,
    revision: Uuid,
    reader: Uuid,
    stranger: Uuid,
    unknown: Uuid,
) {
    let save = || upload(Uuid::new_v4(), "part.FCStd", CAD, Some(revision));
    let anonymous = case.post(case.id, save()).header("X-Prism3D-Upload", "1");
    response_json(anonymous.send().await.unwrap(), 401).await;
    let unmarked = case
        .post(case.id, save())
        .header("X-Prism3D-Profile", case.writer.to_string());
    response_json(unmarked.send().await.unwrap(), 403).await;
    for (id, profile) in [
        (case.id, reader),
        (case.id, stranger),
        (unknown, case.writer),
    ] {
        let response = case
            .post(id, save())
            .header("X-Prism3D-Profile", profile.to_string())
            .header("X-Prism3D-Upload", "1")
            .send()
            .await
            .unwrap();
        response_json(response, 404).await;
    }
}
