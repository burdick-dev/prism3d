use std::sync::atomic::{AtomicBool, Ordering};

use super::{
    BUCKET_BUDGET, DisposableCustody, Fixture, ProtectedBucket, REGION, S3Deployment, S3Transport,
    enrollment,
};
use crate::{
    Api, Arc, ByteStream, Config, Duration, Rustfs, SOURCE, Uuid, Value, fixture, form, json,
    originals, overwrite_blob, response_json, revisions, settings,
};

struct FreshLibrary {
    api: Api,
    admin: Uuid,
    local: Uuid,
    storage: Rustfs,
    endpoint: String,
    _root: tempfile::TempDir,
    storage_db: test_support::Postgres,
}

impl FreshLibrary {
    async fn start(storage: Rustfs, relay: Option<String>) -> Self {
        Self::start_with_slots(storage, relay, []).await
    }

    async fn start_with_slots<const N: usize>(
        storage: Rustfs,
        relay: Option<String>,
        extra_slots: [(&str, ProtectedBucket); N],
    ) -> Self {
        let root = tempfile::tempdir().unwrap();
        let db = test_support::postgres().await;
        let mut registry = Fixture::registry(&storage, &root, &db).await;
        let endpoint = relay.unwrap_or_else(|| storage.server.endpoint.clone());
        if endpoint != storage.server.endpoint || !extra_slots.is_empty() {
            let slot = ProtectedBucket::new(
                &endpoint,
                REGION,
                &storage.bucket,
                BUCKET_BUDGET,
                Arc::new(DisposableCustody),
                S3Transport::TrustedPrivateHttp,
            )
            .unwrap();
            let slots = [("remote", slot)]
                .into_iter()
                .chain(extra_slots)
                .map(|(key, slot)| (key.into(), slot))
                .collect();
            registry = registry.with_s3(S3Deployment::new([7; 32], slots));
        }
        let local = registry
            .register("Library", "Workshop Library")
            .await
            .unwrap()
            .id;
        let managed = project_service::ManagedStorage::from_registry(
            Uuid::new_v4(),
            Arc::new(registry),
            local,
        );
        let api = Api::start(Config::default().with_managed_storage(managed)).await;
        Self {
            api,
            admin: Uuid::new_v4(),
            local: local.into(),
            endpoint,
            storage,
            _root: root,
            storage_db: db,
        }
    }

    async fn fresh() -> Self {
        Self::start(Rustfs::start().await, None).await
    }

    async fn settings(&self) -> Value {
        settings::read(&self.api, self.admin).await
    }

    async fn save(&self, action: Value, status: u16) -> Value {
        settings::save(&self.api, Some(self.admin), action, status).await
    }

    fn add_s3(&self, current: &Value) -> Value {
        enrollment(&self.storage, current, &self.endpoint)
    }

    async fn enroll(&self) -> (Value, Uuid) {
        let current = self.settings().await;
        let enrolled = self.save(self.add_s3(&current), 200).await;
        let remote = enrolled["locations"]
            .as_array()
            .unwrap()
            .iter()
            .find(|location| location["name"] == "Remote Library")
            .unwrap();
        let id = revisions::uuid(&remote["id"]);
        (enrolled, id)
    }
}

fn location(settings: &Value, id: Uuid) -> &Value {
    settings["locations"]
        .as_array()
        .unwrap()
        .iter()
        .find(|location| location["id"] == id.to_string())
        .unwrap()
}

fn edit(action: &str, id: Uuid, current: &Value) -> Value {
    json!({"action":action, "id":id, "revision":current["revision"]})
}

fn rename(id: Uuid, current: &Value, name: &str) -> Value {
    let mut request = edit("rename", id, current);
    request["name"] = json!(name);
    request
}

fn rotate(storage: &Rustfs, id: Uuid, current: &Value) -> Value {
    let mut request = edit("rotate", id, current);
    request["access_key_id"] = json!(storage.server.access);
    request["secret_access_key"] = json!(storage.server.secret);
    request
}

#[tokio::test]
async fn an_interrupted_removal_does_not_block_reusing_the_name_after_reload() {
    let f = FreshLibrary::fresh().await;
    let (initial, remote) = f.enroll().await;
    f.interrupt_projects_commit().await;
    f.save(edit("remove", remote, &initial), 500).await;
    f.restore_projects_commit().await;

    let destinations = f.api.endpoint.replace("/library", "/storage/destinations");
    let picker = f
        .api
        .client
        .get(destinations)
        .header("X-Prism3D-Profile", f.admin.to_string())
        .send()
        .await
        .unwrap();
    let picker = response_json(picker, 200).await;
    assert_eq!(location(&picker, remote)["available"], false);

    f.save(rename(f.local, &initial, "Remote Library"), 409)
        .await;
    let repaired = f.settings().await;
    assert_ne!(repaired["revision"], initial["revision"]);
    assert_eq!(repaired["locations"], json!([location(&repaired, f.local)]));
    let renamed = f
        .save(rename(f.local, &repaired, "Remote Library"), 200)
        .await;
    assert_eq!(location(&renamed, f.local)["name"], "Remote Library");
    assert_eq!(location(&renamed, f.local)["is_default"], true);
    let contents = f
        .storage
        .s3
        .list_objects_v2()
        .bucket(&f.storage.bucket)
        .send()
        .await
        .unwrap();
    assert_eq!(contents.key_count(), Some(1)); // Storage did not erase the marker.
}

impl FreshLibrary {
    async fn interrupt_projects_commit(&self) {
        // Force a rollback at the Projects publish step, after Storage commits.
        let fixture = if self.api.pool().postgres().is_some() {
            "create function interrupt_settings_edit() returns trigger language plpgsql as $$
             begin raise exception 'test cut before Projects commit'; end; $$;
             create trigger cut_settings before update of revision on project_storage_settings
             for each row execute function interrupt_settings_edit()"
        } else {
            "create trigger cut_settings before update of revision on project_storage_settings
             begin select raise(abort, 'test cut before Projects commit'); end"
        };
        crate::owner_sql!(self.api.pool(), sqlx::raw_sql(fixture), execute).unwrap();
    }

    async fn restore_projects_commit(&self) {
        let fixture = if self.api.pool().postgres().is_some() {
            "drop trigger cut_settings on project_storage_settings; drop function interrupt_settings_edit()"
        } else {
            "drop trigger cut_settings"
        };
        crate::owner_sql!(self.api.pool(), sqlx::raw_sql(fixture), execute).unwrap();
    }

    async fn registry_revision(&self, id: Uuid) -> Uuid {
        sqlx::query_scalar("select revision from storage_locations where id=$1")
            .bind(id)
            .fetch_one(&self.storage_db.pool)
            .await
            .unwrap()
    }
}

#[tokio::test]
async fn a_stale_form_cannot_rotate_again_after_the_first_rotation_committed_only_in_storage() {
    let f = FreshLibrary::fresh().await;
    let (initial, remote) = f.enroll().await;
    let initial_bucket_revision = f.registry_revision(remote).await;
    let request = rotate(&f.storage, remote, &initial);
    f.interrupt_projects_commit().await;
    f.save(request.clone(), 500).await;
    f.restore_projects_commit().await;
    let committed_bucket_revision = f.registry_revision(remote).await;
    assert_ne!(committed_bucket_revision, initial_bucket_revision);

    let other_admin = Uuid::new_v4();
    settings::save(&f.api, Some(other_admin), request, 409).await;
    assert_eq!(f.registry_revision(remote).await, committed_bucket_revision);
    let refreshed = settings::read(&f.api, other_admin).await;
    assert_ne!(refreshed["revision"], initial["revision"]);
    assert_eq!(refreshed["locations"], initial["locations"]);
    let retried = f.save(rotate(&f.storage, remote, &refreshed), 200).await;
    assert_ne!(retried["revision"], refreshed["revision"]);
    assert_ne!(f.registry_revision(remote).await, committed_bucket_revision);
}

#[tokio::test]
async fn get_refreshes_the_settings_revision_after_an_interrupted_rotation() {
    let f = FreshLibrary::fresh().await;
    let (initial, remote) = f.enroll().await;
    f.interrupt_projects_commit().await;
    f.save(rotate(&f.storage, remote, &initial), 500).await;
    f.restore_projects_commit().await;

    let refreshed = f.settings().await;
    assert_ne!(refreshed["revision"], initial["revision"]);
    assert_eq!(refreshed["locations"], initial["locations"]);
    assert_eq!(f.settings().await, refreshed);
}

#[tokio::test]
async fn an_interrupted_removal_keeps_a_locked_projection_until_the_writer_leaves() {
    let f = FreshLibrary::fresh().await;
    let (initial, remote) = f.enroll().await;
    f.interrupt_projects_commit().await;
    f.save(edit("remove", remote, &initial), 500).await;
    f.restore_projects_commit().await;
    let local_revision = f.registry_revision(f.local).await;

    if let Some(pool) = f.api.pool().postgres() {
        let mut writer = pool.begin().await.unwrap();
        sqlx::query("select id from project_storage_locations where id=$1 for key share")
            .bind(remote)
            .fetch_one(&mut *writer)
            .await
            .unwrap();
        let locked = f.settings().await;
        assert_eq!(location(&locked, remote)["available"], false);
        f.save(rename(f.local, &locked, "Remote Library"), 409)
            .await;
        assert_eq!(f.registry_revision(f.local).await, local_revision);
        writer.rollback().await.unwrap();
    } else {
        // SQLite cannot reconcile a projection while another writer owns the database.
        let writer = f
            .api
            .pool()
            .sqlite()
            .unwrap()
            .begin_with("BEGIN IMMEDIATE")
            .await
            .unwrap();
        f.save(rename(f.local, &initial, "Remote Library"), 500)
            .await;
        let projected: Uuid =
            sqlx::query_scalar("select id from project_storage_locations where id=$1")
                .bind(remote)
                .fetch_one(f.api.pool().sqlite().unwrap())
                .await
                .unwrap();
        assert_eq!(projected, remote);
        assert_eq!(f.registry_revision(f.local).await, local_revision);
        writer.rollback().await.unwrap();
    }

    let repaired = f.settings().await;
    assert_eq!(repaired["locations"], json!([location(&repaired, f.local)]));
    let renamed = f
        .save(rename(f.local, &repaired, "Remote Library"), 200)
        .await;
    assert_eq!(location(&renamed, f.local)["name"], "Remote Library");
}

#[tokio::test]
async fn a_catalog_outage_during_removal_preserves_the_projects_location_and_revision() {
    let f = FreshLibrary::fresh().await;
    let (initial, remote) = f.enroll().await;
    f.storage_db.pool.close().await;

    f.save(edit("remove", remote, &initial), 503).await;
    let projected: Uuid = crate::owner_sql!(
        f.api.pool(),
        sqlx::query_scalar("select id from project_storage_locations where id=$1").bind(remote),
        fetch_one
    )
    .unwrap();
    assert_eq!(projected, remote);
    let revision: Uuid = crate::owner_sql!(
        f.api.pool(),
        sqlx::query_scalar("select revision from project_storage_settings"),
        fetch_one
    )
    .unwrap();
    assert_eq!(revision, revisions::uuid(&initial["revision"]));

    let response = f
        .api
        .client
        .get(f.api.endpoint.replace("/library", "/storage/destinations"))
        .header("X-Prism3D-Profile", f.admin.to_string())
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 503);
}

#[tokio::test]
async fn the_release_bootstrap_location_cannot_be_removed_even_after_changing_the_default() {
    let f = FreshLibrary::fresh().await;
    let (initial, remote) = f.enroll().await;
    let changed = f.save(edit("make_default", remote, &initial), 200).await;
    assert_eq!(location(&changed, f.local)["is_default"], false);
    f.save(edit("remove", f.local, &changed), 409).await;
    let same = f.settings().await;
    assert_eq!(location(&same, f.local)["available"], true);
    assert_eq!(location(&same, remote)["is_default"], true);
}

#[tokio::test]
async fn an_invalid_location_name_does_not_change_the_current_settings_revision() {
    let f = FreshLibrary::fresh().await;
    let (initial, remote) = f.enroll().await;
    f.save(rename(remote, &initial, "   "), 422).await;
    assert_eq!(f.settings().await, initial);
}

#[tokio::test]
async fn fresh_projects_lists_local_as_the_default_and_uses_it_for_an_implicit_import() {
    let f = FreshLibrary::fresh().await;
    let url = f.api.endpoint.replace("/library", "/storage/destinations");
    let writer = Uuid::new_v4();
    let picker = f
        .api
        .client
        .get(url)
        .header("X-Prism3D-Profile", writer.to_string())
        .send()
        .await
        .unwrap();
    let picker = response_json(picker, 200).await;
    assert_eq!(picker["locations"].as_array().unwrap().len(), 1);
    let local = location(&picker, f.local);
    assert_eq!(local["name"], "Workshop Library");
    assert_eq!(local["is_default"], true);
    assert_eq!(local["available"], true);

    let bytes = fixture();
    let request = form(Uuid::new_v4(), "Desk bracket", SOURCE, bytes.clone());
    let saved = response_json(f.api.import(writer, request).await, 201).await;
    assert_eq!(saved["location_id"], f.local.to_string());
    originals::assert_bytes(&f.api, writer, &saved, &bytes).await;
    assert_eq!(location(&f.settings().await, f.local)["kind"], "filesystem");
}

async fn member_cannot_save(f: &FreshLibrary, request: &Value) {
    let url = f.api.endpoint.replace("/library", "/storage/settings");
    let member = f
        .api
        .client
        .put(url)
        // Same profile, but the trusted Host did not grant Admin on this request.
        .header("X-Prism3D-Profile", f.admin.to_string())
        .header("X-Prism3D-Role", "member")
        .json(request)
        .send()
        .await
        .unwrap();
    assert_eq!(member.status(), 403, "{}", request["action"]);
}

#[tokio::test]
async fn each_storage_mutation_requires_the_host_to_grant_admin() {
    let f = FreshLibrary::fresh().await;
    let initial = f.settings().await;
    let add = f.add_s3(&initial);
    member_cannot_save(&f, &add).await;
    let added = f.save(add, 200).await;
    let remote = revisions::uuid(&added["locations"][1]["id"]);
    assert_eq!(location(&added, remote)["name"], "Remote Library");

    let name = rename(remote, &added, "Studio");
    member_cannot_save(&f, &name).await;
    let named = f.save(name, 200).await;
    assert_eq!(location(&named, remote)["name"], "Studio");

    let rotation = rotate(&f.storage, remote, &named);
    member_cannot_save(&f, &rotation).await;
    let rotated = f.save(rotation, 200).await;
    assert_eq!(location(&rotated, remote)["available"], true);

    let select = edit("make_default", remote, &rotated);
    member_cannot_save(&f, &select).await;
    let selected = f.save(select, 200).await;
    assert_eq!(location(&selected, remote)["is_default"], true);
    let local_again = f.save(edit("make_default", f.local, &selected), 200).await;

    let remove = edit("remove", remote, &local_again);
    member_cannot_save(&f, &remove).await;
    let removed = f.save(remove, 200).await;
    assert_eq!(removed["locations"], json!([location(&removed, f.local)]));
}

#[tokio::test]
async fn a_stale_settings_revision_cannot_overwrite_a_committed_rename() {
    let f = FreshLibrary::fresh().await;
    let initial = f.settings().await;
    let committed = f.save(rename(f.local, &initial, "Workshop"), 200).await;
    assert_ne!(committed["revision"], initial["revision"]);
    assert_eq!(location(&committed, f.local)["name"], "Workshop");

    f.save(rename(f.local, &initial, "Stale editor"), 409).await;
    assert_eq!(f.settings().await, committed);
}

#[tokio::test]
async fn even_an_empty_default_location_cannot_be_removed() {
    let f = FreshLibrary::fresh().await;
    let (current, remote) = f.enroll().await;
    let selected = f.save(edit("make_default", remote, &current), 200).await;
    assert_eq!(location(&selected, remote)["in_use"], false);
    assert_eq!(location(&selected, remote)["is_default"], true);

    f.save(edit("remove", remote, &selected), 409).await;
    assert_eq!(f.settings().await, selected);
}

#[tokio::test]
async fn a_nondefault_location_with_a_project_cannot_be_removed() {
    let f = FreshLibrary::fresh().await;
    let (_, remote) = f.enroll().await;
    let bytes = fixture();
    let request = form(Uuid::new_v4(), "Desk bracket", SOURCE, bytes.clone())
        .text("location_id", remote.to_string());
    let saved = response_json(f.api.import(f.admin, request).await, 201).await;
    assert_eq!(saved["location_id"], remote.to_string());
    let bound = f.settings().await;
    assert_eq!(location(&bound, remote)["in_use"], true);
    assert_eq!(location(&bound, remote)["is_default"], false);

    f.save(edit("remove", remote, &bound), 409).await;
    assert_eq!(f.settings().await, bound);
    originals::assert_bytes(&f.api, f.admin, &saved, &bytes).await;
}

#[tokio::test]
async fn removal_conflicts_during_an_upload_before_the_location_has_a_saved_project() {
    let storage = Rustfs::start().await;
    let armed = Arc::new(AtomicBool::new(false));
    let gate = armed.clone();
    // The first GET after enrollment checks the bucket binding before Storage
    // reserves a write. A Storage write or a saved project could mask a lost Projects fence.
    let (endpoint, relay, checking, resume) =
        settings::gated_relay(storage.server.endpoint.clone(), move |request| {
            gate.load(Ordering::SeqCst) && request.method() == reqwest::Method::GET
        })
        .await;
    let f = FreshLibrary::start(storage, Some(endpoint)).await;
    let (current, remote) = f.enroll().await;
    assert_eq!(location(&current, remote)["is_default"], false);
    assert_eq!(location(&current, remote)["in_use"], false);
    let bytes = fixture();
    let request = form(Uuid::new_v4(), "Desk bracket", SOURCE, bytes.clone())
        .text("location_id", remote.to_string());
    armed.store(true, Ordering::SeqCst);

    let (uploaded, ()) = tokio::join!(f.api.import(f.admin, request), async {
        tokio::time::timeout(Duration::from_secs(5), checking.notified())
            .await
            .expect("upload reached the bucket binding check");
        f.save(edit("remove", remote, &current), 409).await;
        resume.notify_one();
    });
    let saved = response_json(uploaded, 201).await;
    assert_eq!(saved["location_id"], remote.to_string());
    originals::assert_bytes(&f.api, f.admin, &saved, &bytes).await;
    relay.abort();
}

#[tokio::test]
async fn credentials_for_a_real_unapproved_bucket_do_not_allow_it_to_be_enrolled() {
    let f = FreshLibrary::fresh().await;
    let unapproved = Rustfs::start().await;
    let initial = f.settings().await;
    let rejected = enrollment(&unapproved, &initial, &unapproved.server.endpoint);
    f.save(rejected, 409).await;
    assert_eq!(f.settings().await, initial);
    let contents = unapproved
        .s3
        .list_objects_v2()
        .bucket(&unapproved.bucket)
        .send()
        .await
        .unwrap();
    assert_eq!(contents.key_count(), Some(0));

    let accepted = f.save(f.add_s3(&initial), 200).await;
    assert_eq!(
        accepted["locations"][1]["external"],
        json!({"endpoint":f.endpoint, "region":REGION, "bucket":f.storage.bucket})
    );
}

struct NeverContactAws;

impl super::BucketCustody for NeverContactAws {
    fn check(&self) -> Result<(), super::StorageError> {
        // Distinguish selecting this slot from no match, without contacting AWS.
        Err(super::StorageError::Forbidden)
    }
}

fn aws_slot(endpoint: &str, bucket: &str) -> ProtectedBucket {
    ProtectedBucket::new(
        endpoint,
        REGION,
        bucket,
        BUCKET_BUDGET,
        Arc::new(NeverContactAws),
        S3Transport::Tls,
    )
    .unwrap()
}

#[tokio::test]
async fn a_null_endpoint_selects_only_a_unique_approved_amazon_s3_slot() {
    let aws_global = "https://s3.amazonaws.com";
    let aws_regional = "https://s3.us-east-1.amazonaws.com";
    let f = FreshLibrary::start_with_slots(
        Rustfs::start().await,
        None,
        [
            ("unique", aws_slot(aws_regional, "unique-settings-test")),
            (
                "regional",
                aws_slot(aws_regional, "ambiguous-settings-test"),
            ),
            ("global", aws_slot(aws_global, "ambiguous-settings-test")),
        ],
    )
    .await;
    let initial = f.settings().await;
    let mut request = f.add_s3(&initial);
    request["endpoint"] = Value::Null;
    f.save(request.clone(), 409).await; // The matching RustFS slot needs its endpoint.
    request["bucket"] = json!("ambiguous-settings-test");
    f.save(request.clone(), 409).await;
    request["bucket"] = json!("unique-settings-test");
    f.save(request, 403).await; // The unique AWS slot was selected and checked custody.
    assert_eq!(f.settings().await, initial);

    let enrolled = f.save(f.add_s3(&initial), 200).await;
    assert_eq!(
        enrolled["locations"][1]["external"],
        json!({"endpoint":f.endpoint, "region":REGION, "bucket":f.storage.bucket})
    );
}

#[tokio::test]
async fn an_approved_bucket_must_be_empty_before_it_can_be_enrolled() {
    let f = FreshLibrary::fresh().await;
    let initial = f.settings().await;
    let key = "already-present.step";
    let existing = b"do not adopt or overwrite this object";
    overwrite_blob(&f.storage, key, ByteStream::from_static(existing)).await;

    f.save(f.add_s3(&initial), 409).await;
    assert_eq!(f.settings().await, initial);
    let object = f
        .storage
        .s3
        .get_object()
        .bucket(&f.storage.bucket)
        .key(key)
        .send()
        .await
        .unwrap();
    assert_eq!(
        object.body.collect().await.unwrap().into_bytes(),
        existing.as_slice()
    );
    f.storage
        .s3
        .delete_object()
        .bucket(&f.storage.bucket)
        .key(key)
        .send()
        .await
        .unwrap();

    let enrolled = f.save(f.add_s3(&initial), 200).await;
    assert_eq!(
        enrolled["locations"][1]["external"]["bucket"],
        f.storage.bucket
    );
}

#[tokio::test]
async fn exact_originals_keep_their_location_after_rotation_and_a_default_change() {
    let f = FreshLibrary::fresh().await;
    let (current, remote) = f.enroll().await;
    let selected = f.save(edit("make_default", remote, &current), 200).await;
    let bytes = fixture();
    let before = form(Uuid::new_v4(), "Desk bracket", SOURCE, bytes.clone());
    let remote_project = response_json(f.api.import(f.admin, before).await, 201).await;
    assert_eq!(remote_project["location_id"], remote.to_string());

    let rotated = f.save(rotate(&f.storage, remote, &selected), 200).await;
    assert_ne!(rotated["revision"], selected["revision"]);
    assert_eq!(location(&rotated, remote)["available"], true);
    originals::assert_bytes(&f.api, f.admin, &remote_project, &bytes).await;

    let changed = f.save(edit("make_default", f.local, &rotated), 200).await;
    assert_eq!(location(&changed, f.local)["is_default"], true);
    // The new default does not have these bytes. Read the old project before
    // creating another copy of the same fixture at the new default.
    originals::assert_bytes(&f.api, f.admin, &remote_project, &bytes).await;
    let after = form(Uuid::new_v4(), "Second bracket", SOURCE, bytes);
    let local_project = response_json(f.api.import(f.admin, after).await, 201).await;
    assert_eq!(local_project["location_id"], f.local.to_string());
}

#[tokio::test]
async fn settings_add_rotate_and_read_responses_never_echo_bucket_credentials() {
    let f = FreshLibrary::fresh().await;
    let (added, remote) = f.enroll().await;
    let invalid = "incorrect-fixture-secret";
    let mut request = rotate(&f.storage, remote, &added);
    request["secret_access_key"] = json!(invalid);
    let rejected = f.save(request, 503).await;
    assert_eq!(f.settings().await, added);

    let rotated = f.save(rotate(&f.storage, remote, &added), 200).await;
    let current = f.settings().await;
    for response in [&added, &rotated, &current] {
        assert_eq!(
            location(response, remote)["external"],
            json!({"endpoint":f.endpoint, "region":REGION, "bucket":f.storage.bucket})
        );
    }
    for response in [added, rejected, rotated, current] {
        let json = response.to_string();
        for credential in [
            f.storage.server.access.as_str(),
            f.storage.server.secret.as_str(),
            invalid,
        ] {
            assert!(
                !json.contains(credential),
                "Settings leaked a bucket credential"
            ); // allow-text-assert: storage credentials are secrets
        }
    }
}
