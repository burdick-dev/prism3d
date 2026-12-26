use prism3d_storage::registry::LocalRegistry;
use project_service::ManagedStorage;

use super::*;

struct Workshop {
    api: Api,
    admin: Uuid,
    _disk: tempfile::TempDir,
}

impl Workshop {
    async fn start() -> Self {
        let disk = tempdir().await;
        let base = disk.path().canonicalize().unwrap();
        let roots = ["Local", "Drive"].map(|key| (key.to_owned(), base.join(key)));
        for (_, path) in &roots {
            tokio::fs::create_dir(path).await.unwrap();
        }
        let pool = sqlx::SqlitePool::connect("sqlite::memory:").await.unwrap();
        let registry = Arc::new(LocalRegistry::sqlite(pool, roots.into()).await.unwrap());
        let installation = registry.installation().await.unwrap();
        registry
            .initialize_fresh_local(installation.initial, "Local", "Library")
            .await
            .unwrap();
        let managed =
            ManagedStorage::from_registry(installation.lineage, registry, installation.initial);
        Self {
            api: Api::start(Config::default().with_managed_storage(managed)).await,
            admin: Uuid::new_v4(),
            _disk: disk,
        }
    }

    fn url(&self) -> String {
        self.api.endpoint.replace("/library", "/storage/admin")
    }

    fn authorize(&self, request: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        request
            .header("X-Prism3D-Profile", self.admin.to_string())
            .header("X-Prism3D-Role", "admin")
    }

    async fn overview(&self) -> Value {
        let response = self
            .authorize(self.api.client.get(self.url()))
            .send()
            .await
            .unwrap();
        response_json(response, 200).await
    }

    async fn edit(&self, body: Value, expected: u16) {
        let response = self
            .authorize(self.api.client.put(self.url()))
            .json(&body)
            .send()
            .await
            .unwrap();
        assert_eq!(response.headers()["cache-control"], "private, no-store");
        let status = response.status();
        let text = response.text().await.unwrap();
        assert!(!text.contains("sensitive-input")); // allow-text-assert: untrusted fields must not leak through error responses
        assert_eq!(status, expected, "{text}");
        if expected == 204 {
            assert!(text.is_empty());
        }
    }

    async fn add_drive(&self) -> Value {
        self.edit(
            json!({"action":"add_filesystem","name":"Archive","root":"Drive"}),
            204,
        )
        .await;
        self.overview().await
    }
}

fn action(action: &str, settings: &Value, index: usize) -> Value {
    json!({"action":action, "id":settings["locations"][index]["id"], "revision":settings["projects"]["revision"]})
}

#[tokio::test]
async fn new_project_defaults_and_removal_use_the_owner_revision_and_usage_fence() {
    let workshop = Workshop::start().await;
    let start = workshop.overview().await;
    assert_eq!(start["roots"], json!(["Drive"]));
    assert_eq!(start["locations"][0]["kind"], "local");
    assert_eq!(start["locations"][0]["removable"], false);
    let added = workshop.add_drive().await;
    let archive = &added["locations"][0];
    assert_eq!(archive["name"], "Archive");
    assert_eq!(archive["removable"], true);
    let change = action("make_default", &added, 0);
    workshop.edit(change.clone(), 204).await;
    workshop.edit(change, 409).await;
    let defaults = workshop.overview().await;
    assert_eq!(defaults["projects"]["default_id"], archive["id"]);
    assert_eq!(defaults["locations"][0]["removable"], false);
    workshop.edit(action("remove", &defaults, 0), 409).await;
    workshop
        .edit(action("make_default", &defaults, 1), 204)
        .await;
    let restore = workshop.overview().await;
    workshop.edit(action("remove", &restore, 0), 204).await;
    let remaining = read(&workshop.api, workshop.admin).await;
    assert_eq!(remaining["locations"].as_array().unwrap().len(), 1);
    assert_eq!(remaining["locations"][0]["id"], start["locations"][0]["id"]);
}

#[tokio::test]
async fn policy_and_capacity_edits_do_not_expose_private_files_or_grant_a_move() {
    let w = Workshop::start().await;
    let added = w.add_drive().await;
    let archive = &added["locations"][0];
    let local = &added["locations"][1];
    let writer = Uuid::new_v4();
    let form = local::upload(
        Uuid::new_v4(),
        revisions::uuid(&local["id"]),
        "sensitive-input.3mf",
        &fixture(),
    );
    let project = response_json(local::send(&w.api, writer, form).await, 201).await;
    let rename = json!({"action":"rename","id":archive["id"],"revision":archive["revision"],"name":"Backup disk"});
    w.edit(rename.clone(), 204).await;
    w.edit(rename, 409).await;
    let updated = w.overview().await;
    assert_eq!(updated["locations"][0]["name"], "Backup disk");
    w.edit(json!({"action":"quota","id":archive["id"],"revision":updated["locations"][0]["revision"],"bytes":"8192"}), 204).await;
    let revision = &w.overview().await["locations"][0]["revision"];
    let warning = json!({"kind":"percent","value":20});
    w.edit(
        json!({"action":"warning","id":archive["id"],"revision":revision,"warning":warning}),
        204,
    )
    .await;
    w.edit(json!({
        "action":"save_policy","id":null,"revision":null,"name":"Move by age","initial_id":local["id"],
        "transition":{"trigger":"age_seconds","value":"0","destination_id":archive["id"]}
    }), 204).await;
    let report = w.overview().await;
    assert_eq!(report["locations"][0]["capacity"]["warning"], warning);
    assert_eq!(report["locations"][0]["removable"], false);
    assert_eq!(report["policies"][0]["name"], "Move by age");
    let public = report.to_string();
    assert!(!public.contains("sensitive-input")); // allow-text-assert: private filename must not reach the Admin
    assert!(!public.contains(&writer.to_string()));
    assert!(!public.contains(&project_id(&project).to_string()));
    let port = w.api.staging.tiering().unwrap();
    assert_eq!(
        port.assignment(writer, project_id(&project)).await.unwrap(),
        None
    );
    w.edit(action("remove", &report, 0), 409).await;
}

#[tokio::test]
async fn invalid_commands_do_not_echo_input_or_replace_the_catalog() {
    let w = Workshop::start().await;
    let start = w.overview().await;
    w.edit(
        json!({"action":"add_filesystem","root":"/sensitive-input","name":"Private"}),
        422,
    )
    .await;
    w.edit(json!({"action":"make_default","id":Uuid::new_v4(),"revision":Uuid::new_v4(),"role":"sensitive-input"}),422).await;
    w.edit(
        json!({"action":"add_filesystem","root":"Drive","name":"Library"}),
        409,
    )
    .await;
    assert_eq!(w.overview().await["projects"], start["projects"]);
}
