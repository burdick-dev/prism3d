use std::fs::{self, File};
use std::time::SystemTime;

use super::*;

struct Inbox {
    api: Api,
    profile: Uuid,
    directory: tempfile::TempDir,
}

impl Inbox {
    async fn start() -> Self {
        let profile = Uuid::new_v4();
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path().canonicalize().unwrap();
        fs::create_dir(root.join("input")).unwrap();
        fs::create_dir(root.join("output")).unwrap();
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

    fn put(&self, bytes: &[u8]) -> std::path::PathBuf {
        let path = self.directory.path().join("input").join(FILE_NAME);
        fs::write(&path, bytes).unwrap();
        File::open(&path)
            .unwrap()
            .set_modified(SystemTime::now() - Duration::from_secs(60))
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
async fn only_allowed_profiles_see_or_import_from_a_named_inbox() {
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
    inbox.put(&fixture());
    let id = inbox.connect().await;
    let version = inbox.version().await;
    inbox.list(None, "My models", 401).await;
    let forbidden = inbox.list(Some(stranger), "My models", 404).await;
    let unknown = inbox.list(Some(stranger), "Unknown", 404).await;
    assert_eq!(forbidden, unknown);
    let unavailable = inbox.list(Some(stranger), "Workshop", 503).await;
    assert!(!unavailable.to_string().contains("unmounted"));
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
    let original = inbox.put(&bytes);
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
    assert_eq!(project["location_id"], id);
    assert_eq!(fs::read(&original).unwrap(), bytes);
    assert_eq!(fs::read_dir(original.parent().unwrap()).unwrap().count(), 1);
    fs::remove_file(original).unwrap();
    assert_eq!(response_json(import().await, 200).await, project);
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
async fn changed_invalid_and_ambiguous_inbox_inputs_never_publish() {
    let inbox = Inbox::start().await;
    let id = inbox.connect().await;
    inbox.put(b"not a 3mf");
    let old = inbox.version().await;
    let submit = |form| inbox.api.import(inbox.profile, form);
    response_json(submit(selection(Uuid::new_v4(), &id, &old)).await, 422).await;
    inbox.put(&fixture());
    response_json(submit(selection(Uuid::new_v4(), &id, &old)).await, 422).await;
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
