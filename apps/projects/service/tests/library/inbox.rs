use std::time::SystemTime;

use tokio::fs;
use tokio::task::spawn_blocking;

use super::*;

#[path = "inbox/reviewed.rs"]
mod reviewed;

struct Inbox {
    api: Api,
    profile: Uuid,
    directory: tempfile::TempDir,
}

impl Inbox {
    async fn start() -> Self {
        let profile = Uuid::new_v4();
        let directory = spawn_blocking(tempfile::tempdir).await.unwrap().unwrap();
        let root = fs::canonicalize(directory.path()).await.unwrap();
        fs::create_dir(root.join("input")).await.unwrap();
        fs::create_dir(root.join("output")).await.unwrap();
        let config = Config::from_lookup(|key| match key {
            "PROJECT_INBOXES" => Some(
                json!({
                    "My models": {"path":root.join("input"),"access":[profile]},
                    "Workshop": {"path":root.join("unmounted"),"access":"workshop"}
                })
                .to_string(),
            ),
            "PROJECT_STORAGE_ROOTS" => Some(json!({"Vault":root.join("output")}).to_string()),
            _ => None,
        })
        .unwrap();
        let api = Api::start(config).await;
        Self {
            api,
            profile,
            directory,
        }
    }

    async fn connect(&self) -> String {
        let settings = settings::read(&self.api, self.profile).await;
        let response = settings::save(
            &self.api,
            Some(self.profile),
            json!({
                "action":"add_filesystem", "name":"Archive","root":"Vault","revision":settings["revision"]
            }),
            200,
        ).await;
        response["locations"][0]["id"].as_str().unwrap().to_owned()
    }

    async fn put(&self, bytes: &[u8]) -> std::path::PathBuf {
        let path = self.directory.path().join("input").join(FILE_NAME);
        fs::write(&path, bytes).await.unwrap();
        fs::File::open(&path)
            .await
            .unwrap()
            .set_modified(SystemTime::now() - Duration::from_secs(60))
            .await
            .unwrap();
        path
    }

    async fn list(&self, profile: Option<Uuid>, name: &str, status: u16) -> Value {
        let url = self.api.endpoint.replace("/library", "/inbox");
        let mut request = self.api.client.get(url).query(&[("name", name)]);
        if let Some(id) = profile {
            request = request.header("X-Prism3D-Profile", id.to_string());
        }
        response_json(request.send().await.unwrap(), status).await
    }

    async fn version(&self) -> String {
        let response = self.list(Some(self.profile), "My models", 200).await;
        assert_eq!(response["truncated"], false);
        let files = response["files"].as_array().unwrap();
        assert_eq!(files.len(), 1);
        assert_eq!(files[0]["name"], FILE_NAME);
        files[0]["version"].as_str().unwrap().to_owned()
    }
}

fn selection(import: Uuid, destination: &str, version: &str) -> Form {
    Form::new()
        .text("import_id", import.to_string())
        .text("location_id", destination.to_owned())
        .text("source_url", SOURCE)
        .text("search_title", "From Discover")
        .text("inbox", "My models")
        .text("inbox_file", FILE_NAME)
        .text("inbox_version", version.to_owned())
}

#[tokio::test]
async fn only_allowed_profiles_see_or_import_from_a_named_inbox_and_its_path_stays_private() {
    let inbox = Inbox::start().await;
    let stranger = Uuid::new_v4();
    let project_list = |id| inbox.api.get("", Some(id));
    let mine = response_json(project_list(inbox.profile).await, 200).await;
    assert_eq!(mine["inboxes"], json!(["My models", "Workshop"]));
    assert_eq!(
        response_json(project_list(stranger).await, 200).await["inboxes"],
        json!(["Workshop"])
    );
    let empty = inbox.list(Some(inbox.profile), "My models", 200).await;
    assert_eq!(empty, json!({"files":[],"truncated":false}));
    inbox.put(&fixture()).await;
    let id = inbox.connect().await;
    let version = inbox.version().await;
    inbox.list(None, "My models", 401).await;
    let forbidden = inbox.list(Some(stranger), "My models", 404).await;
    let unknown = inbox.list(Some(stranger), "Unknown", 404).await;
    assert_eq!(forbidden, unknown);
    let unavailable = inbox.list(Some(stranger), "Workshop", 503).await;
    assert!(!unavailable.to_string().contains("unmounted")); // allow-text-assert: the server path is private
    response_json(
        inbox
            .api
            .import(stranger, selection(Uuid::new_v4(), &id, &version))
            .await,
        422,
    )
    .await;
    assert_eq!(
        response_json(project_list(stranger).await, 200).await["projects"],
        json!([])
    );
}

#[tokio::test]
async fn import_keeps_the_original_and_replays_after_the_input_disappears() {
    let inbox = Inbox::start().await;
    let id = inbox.connect().await;
    let bytes = fixture();
    let original = inbox.put(&bytes).await;
    let version = inbox.version().await;
    let receipt = Uuid::new_v4();
    let import = || {
        inbox
            .api
            .import(inbox.profile, selection(receipt, &id, &version))
    };
    let project = response_json(import().await, 201).await;
    assert_eq!(project["file_name"], FILE_NAME);
    assert_eq!(project["title"], "From Discover");
    assert_eq!(project["source_url"], SOURCE);
    let files = format!("/{}/files", project_id(&project));
    let history = response_json(inbox.api.get(&files, Some(inbox.profile)).await, 200).await;
    let revision = &history["files"][0]["revisions"][0];
    assert_eq!(revision["origin"], "manual_import");
    assert_eq!(revision["attribution"]["method"], "inbox");
    assert_eq!(project["location_id"], id);
    assert_eq!(fs::read(&original).await.unwrap(), bytes);
    let mut files = fs::read_dir(original.parent().unwrap()).await.unwrap();
    assert_eq!(files.next_entry().await.unwrap().unwrap().path(), original);
    assert!(files.next_entry().await.unwrap().is_none());
    fs::remove_file(original).await.unwrap();
    assert_eq!(response_json(import().await, 200).await, project);
    originals::assert_bytes(&inbox.api, inbox.profile, &project, &bytes).await;
    let path = format!(
        "/{}/revisions/{}/download",
        project["id"].as_str().unwrap(),
        project["revision_id"].as_str().unwrap()
    );
    assert_roundtrip(inbox.api.get(&path, Some(inbox.profile)).await).await;
    let list = response_json(inbox.api.get("", Some(inbox.profile)).await, 200).await;
    assert_eq!(list["projects"], json!([project]));
}

#[tokio::test]
async fn filesystem_reuse_rejects_an_original_too_large_to_fetch() {
    use sha2::{Digest, Sha256};

    let inbox = Inbox::start().await;
    let id = inbox.connect().await;
    let bytes = fixture();
    inbox.put(&bytes).await;
    let version = inbox.version().await;
    let import = || {
        inbox
            .api
            .import(inbox.profile, selection(Uuid::new_v4(), &id, &version))
    };
    let saved = response_json(import().await, 201).await;

    // The payload is correct, but this alternate gzip wraps it in a header
    // larger than the download spool allows for this small archive.
    let mut gzip = flate2::GzBuilder::new()
        .comment("x".repeat(4096))
        .write(Vec::new(), flate2::Compression::fast());
    gzip.write_all(&bytes).unwrap();
    let key = hex::encode(Sha256::digest(&bytes));
    let path = inbox.directory.path().join("output").join(key);
    fs::write(path, gzip.finish().unwrap()).await.unwrap();
    response_json(
        originals::download(&inbox.api, inbox.profile, &saved).await,
        503,
    )
    .await;
    response_json(import().await, 503).await;
}

#[tokio::test]
async fn changed_invalid_and_ambiguous_inbox_inputs_never_publish() {
    let inbox = Inbox::start().await;
    let id = inbox.connect().await;
    inbox.put(b"not a 3mf").await;
    let old = inbox.version().await;
    let submit = |form| inbox.api.import(inbox.profile, form);
    let invalid = response_json(submit(selection(Uuid::new_v4(), &id, &old)).await, 422).await;
    assert_eq!(invalid["code"], "invalid_file");
    assert_eq!(invalid["error"], "The file is not a supported 3MF package.");
    inbox.put(&fixture()).await;
    let stale = response_json(submit(selection(Uuid::new_v4(), &id, &old)).await, 422).await;
    assert_eq!(stale["code"], "invalid_file");
    assert_eq!(
        stale["error"],
        "Refresh the Inbox and choose the file again."
    );
    let version = inbox.version().await;
    let with_file = selection(Uuid::new_v4(), &id, &version)
        .part("file", Part::bytes(fixture()).file_name(FILE_NAME));
    let partial = form(Uuid::new_v4(), "A", SOURCE, fixture()).text("inbox", "My models");
    for bad in [
        with_file,
        partial,
        selection(Uuid::new_v4(), &id, &version).text("inbox_file", "extra.3mf"),
    ] {
        response_json(submit(bad).await, 422).await;
    }
    let list = response_json(inbox.api.get("", Some(inbox.profile)).await, 200).await;
    assert_eq!(list["projects"], json!([]));
}

#[tokio::test]
async fn correcting_text_after_a_validation_failure_can_reuse_the_same_inbox_file() {
    let inbox = Inbox::start().await;
    let id = inbox.connect().await;
    inbox.put(&fixture()).await;
    let version = inbox.version().await;
    let submit = |form| inbox.api.import(inbox.profile, form);
    let invalid = selection(Uuid::new_v4(), &id, &version).text("title", "X".repeat(4097));
    let rejection = response_json(submit(invalid).await, 422).await;
    assert!(rejection.get("code").is_none());
    assert_eq!(
        rejection["error"],
        "Import text fields must be at most 4096 bytes."
    );
    let bad_id = selection(Uuid::new_v4(), "not-a-location", &version);
    let rejection = response_json(submit(bad_id).await, 422).await;
    assert!(rejection.get("code").is_none());
    assert_eq!(rejection["error"], "Choose a valid storage location.");
    let corrected = selection(Uuid::new_v4(), &id, &version).text("title", "Corrected");
    let saved = response_json(submit(corrected).await, 201).await;
    assert_eq!(saved["title"], "Corrected");
    assert_eq!(saved["file_name"], FILE_NAME);
}
