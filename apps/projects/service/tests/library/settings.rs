use super::*;
use tokio::task::spawn_blocking;

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[path = "settings/administration.rs"]
mod administration;

async fn tempdir() -> tempfile::TempDir {
    spawn_blocking(tempfile::tempdir).await.unwrap().unwrap()
}

async fn key_file() -> tempfile::NamedTempFile {
    spawn_blocking(|| {
        let mut key = tempfile::NamedTempFile::new().unwrap();
        let mut bytes = [0; 32];
        getrandom::fill(&mut bytes).unwrap();
        writeln!(key, "{}", hex::encode(bytes)).unwrap();
        key
    })
    .await
    .unwrap()
}

async fn config_with_key(
    key: &tempfile::NamedTempFile,
    bundled: Option<&tempfile::TempDir>,
) -> Config {
    let key = key.path().to_str().unwrap().to_owned();
    let bundled = bundled.map(|dir| dir.path().to_str().unwrap().to_owned());
    spawn_blocking(move || {
        Config::from_lookup(|name| match name {
            "PROJECT_BUILTIN_S3_CREDENTIALS_DIR" => bundled.clone(),
            "PROJECT_STORAGE_SETTINGS_KEY_FILE" => Some(key.clone()),
            _ => None,
        })
        .unwrap()
    })
    .await
    .unwrap()
}

async fn editable_config() -> Config {
    config_with_key(&key_file().await, None).await
}

fn settings_url(api: &Api) -> String {
    api.endpoint
        .replace("/projects/library", "/projects/storage/settings")
}

pub(super) async fn read(api: &Api, profile: Uuid) -> Value {
    let response = api
        .client
        .get(settings_url(api))
        .header("X-Prism3D-Profile", profile.to_string())
        .header("X-Prism3D-Role", "admin")
        .header("Origin", "https://elsewhere.example")
        .send()
        .await
        .unwrap();
    assert!(
        !response
            .headers()
            .contains_key("access-control-allow-origin")
    );
    response_json(response, 200).await
}

pub(super) async fn save(api: &Api, profile: Option<Uuid>, body: Value, status: u16) -> Value {
    let mut request = api.client.put(settings_url(api)).json(&body);
    if let Some(profile) = profile {
        request = request
            .header("X-Prism3D-Profile", profile.to_string())
            .header("X-Prism3D-Role", "admin");
    }
    response_json(request.send().await.unwrap(), status).await
}

fn external(storage: &Rustfs, revision: &Value) -> Value {
    json!({
        "action": "add_s3", "name":"Studio",
        "revision": revision,
        "endpoint": format!("{}/", storage.server.endpoint),
        "bucket": storage.bucket,
        "region": "us-east-1",
        "access_key_id": storage.server.access,
        "secret_access_key": storage.server.secret,
    })
}

#[tokio::test]
async fn standalone_host_must_supply_one_profile_and_one_admin_grant_for_shared_settings() {
    let api = Api::start(Config::default()).await;
    let profile = Uuid::new_v4().to_string();
    let policies = api.endpoint.replace("/library", "/revision-policies");
    for url in [
        settings_url(&api),
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        api.endpoint.replace("/library", "/storage/admin"),
        format!("{policies}/locations/{}", Uuid::new_v4()),
        policies,
    ] {
        for request in [api.client.get(&url), api.client.put(&url).json(&json!({}))] {
            let actor = request.header("X-Prism3D-Profile", &profile);
            let admin = actor.try_clone().unwrap().header("X-Prism3D-Role", "admin");
            let duplicate = admin
                .try_clone()
                .unwrap()
                .header("X-Prism3D-Profile", &profile);
            let ambiguous = admin.header("X-Prism3D-Role", "member");
            assert_eq!(actor.send().await.unwrap().status(), 403, "{url}");
            assert_eq!(duplicate.send().await.unwrap().status(), 401, "{url}");
            assert_eq!(ambiguous.send().await.unwrap().status(), 403, "{url}");
        }
    }
}

#[tokio::test]
async fn requires_a_trusted_profile_and_never_edits_explicit_deployment_storage() {
    let profile = Uuid::new_v4();
    let api = Api::start(Config::default()).await;
    response_json(
        api.client.get(settings_url(&api)).send().await.unwrap(),
        401,
    )
    .await;
    save(&api, None, json!({}), 401).await;
    let current = read(&api, profile).await;
    assert_eq!(current["locations"], json!([]));
    assert_eq!(current["can_add_s3"], false);
    let storage = Rustfs::start().await;
    save(
        &api,
        Some(profile),
        external(&storage, &current["revision"]),
        403,
    )
    .await;
    let api = Api::start(storage.config()).await;
    let current = read(&api, profile).await;
    let managed = &current["locations"][0];
    assert_eq!(managed["kind"], "managed");
    assert!(managed["external"].is_null());
    let url = settings_url(&api);
    for request in [api.client.get(&url), api.client.put(&url).json(&json!({}))] {
        let response = request
            .header("X-Prism3D-Profile", profile.to_string())
            .header("X-Prism3D-Role", "member")
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), 403);
    }
    let picker = api
        .client
        .get(url.replace("/settings", "/destinations"))
        .header("X-Prism3D-Profile", profile.to_string())
        .send()
        .await
        .unwrap();
    let picker = response_json(picker, 200).await;
    assert_eq!(picker["locations"][0]["id"], managed["id"]);
    assert!(picker["locations"][0].get("external").is_none());
    assert!(picker.get("roots").is_none());
    save(
        &api,
        Some(profile),
        json!({
            "action":"rotate","id":managed["id"],"revision":current["revision"],
            "access_key_id":"new","secret_access_key":"new"
        }),
        403,
    )
    .await;
    let saved = response_json(
        api.import(profile, form(Uuid::new_v4(), "Model", SOURCE, fixture()))
            .await,
        201,
    )
    .await;
    let changed = Api::start_on(api.database.clone(), storage.missing_bucket_config()).await;
    let after = read(&changed, profile).await;
    assert_eq!(after["locations"][0]["available"], false);
    assert_eq!(after["locations"][0]["id"], saved["location_id"]);
    response_json(
        changed.get(&download_path(&saved), Some(profile)).await,
        503,
    )
    .await;
}

fn download_path(project: &Value) -> String {
    format!(
        "/{}/revisions/{}/download",
        project["id"].as_str().unwrap(),
        project["revision_id"].as_str().unwrap()
    )
}

#[tokio::test]
async fn a_folder_that_already_holds_other_files_is_not_taken_over_as_a_storage_root() {
    let root = tempdir().await;
    let path = tokio::fs::canonicalize(root.path()).await.unwrap();
    tokio::fs::write(path.join("holiday.jpg"), b"not ours")
        .await
        .unwrap();
    let storage = Rustfs::start().await;
    let roots = json!({"NAS":path});
    let api = Api::start(storage.config_with_roots(&storage.server.endpoint, roots)).await;
    let profile = Uuid::new_v4();
    let initial = read(&api, profile).await;
    let add = json!({
        "action":"add_filesystem","root":"NAS","name":"Archive","revision":initial["revision"]
    });
    save(&api, Some(profile), add, 422).await;
    let mut entries = tokio::fs::read_dir(&path).await.unwrap();
    let only = entries.next_entry().await.unwrap().unwrap();
    assert_eq!(only.file_name(), "holiday.jpg");
    assert!(entries.next_entry().await.unwrap().is_none());
    let after = read(&api, profile).await;
    assert_eq!(after["locations"], initial["locations"]);
    assert_eq!(after["roots"], json!(["NAS"]));
}

#[tokio::test]
async fn a_case_only_duplicate_does_not_change_the_saved_locations() {
    let root = tempdir().await;
    let root = tokio::fs::canonicalize(root.path()).await.unwrap();
    let first = root.join("first");
    let second = root.join("second");
    tokio::fs::create_dir(&first).await.unwrap();
    tokio::fs::create_dir(&second).await.unwrap();
    let roots = json!({"First": first, "Second": second}).to_string();
    let config =
        Config::from_lookup(|key| (key == "PROJECT_STORAGE_ROOTS").then(|| roots.clone())).unwrap();
    let api = Api::start(config).await;
    let profile = Uuid::new_v4();
    let initial = read(&api, profile).await;
    let first = json!({
        "action": "add_filesystem", "root": "First", "name": "Archive",
        "revision": initial["revision"],
    });
    let saved = save(&api, Some(profile), first, 200).await;
    let duplicate = json!({
        "action": "add_filesystem", "root": "Second", "name": "aRCHIVE",
        "revision": saved["revision"],
    });
    save(&api, Some(profile), duplicate, 422).await;
    assert_eq!(read(&api, profile).await, saved);
}

#[tokio::test]
async fn filesystem_roots_are_allowlisted_stay_private_and_removed_ids_never_retarget() {
    let root = tempdir().await;
    let mounts = tokio::fs::canonicalize(root.path()).await.unwrap();
    let path = mounts.join("archive");
    tokio::fs::create_dir(&path).await.unwrap();
    let missing = mounts.join("not-mounted");
    let roots = json!({"NAS":path, "Missing":missing});
    let storage = Rustfs::start().await;
    let api = Api::start(storage.config_with_roots(&storage.server.endpoint, roots)).await;
    let profile = Uuid::new_v4();
    let initial = read(&api, profile).await;
    assert!(!initial.to_string().contains(path.to_str().unwrap())); // allow-text-assert: the server path is private
    let add = |revision: &Value, root: &str| {
        json!({
            "action":"add_filesystem","root":root,"name":"Archive","revision":revision
        })
    };
    for invalid in ["Missing", "../NAS", path.to_str().unwrap()] {
        save(&api, Some(profile), add(&initial["revision"], invalid), 422).await;
    }
    assert!(!tokio::fs::try_exists(missing).await.unwrap());
    let saved = save(&api, Some(profile), add(&initial["revision"], "NAS"), 200).await;
    let archive = &saved["locations"][1];
    assert_eq!(archive["available"], true);
    assert_eq!(saved["roots"], json!(["Missing"]));
    let remove = |id: &Value| json!({"action":"remove","id":id,"revision":saved["revision"]});
    save(
        &api,
        Some(profile),
        remove(&saved["locations"][0]["id"]),
        409,
    )
    .await;
    let removed = save(&api, Some(profile), remove(&archive["id"]), 200).await;
    let again = save(&api, Some(profile), add(&removed["revision"], "NAS"), 200).await;
    assert_ne!(again["locations"][1]["id"], archive["id"]);
    let upload = |id: &Value| {
        form(Uuid::new_v4(), "Stand", SOURCE, fixture())
            .text("location_id", id.as_str().unwrap().to_owned())
    };
    response_json(api.import(profile, upload(&archive["id"])).await, 409).await;
    let id = &again["locations"][1]["id"];
    let project = response_json(api.import(profile, upload(id)).await, 201).await;
    assert_eq!(project["location_id"], *id);
    save(
        &api,
        Some(profile),
        json!({"action":"remove","id":id,"revision":again["revision"]}),
        409,
    )
    .await;
    let renamed = save(
        &api,
        Some(profile),
        json!({
            "action":"rename","id":id,"name":"New name","revision":again["revision"]
        }),
        200,
    )
    .await;
    assert_eq!(renamed["locations"][1]["id"], *id);
    let changed = mounts.join("replacement");
    tokio::fs::create_dir(&changed).await.unwrap();
    let config = storage.config_with_roots(&storage.server.endpoint, json!({"NAS":changed}));
    let restarted = Api::start_on(api.database.clone(), config).await;
    assert_eq!(
        read(&restarted, profile).await["locations"][1]["available"],
        false
    );
    response_json(
        restarted.get(&download_path(&project), Some(profile)).await,
        503,
    )
    .await;
    assert_roundtrip(api.get(&download_path(&project), Some(profile)).await).await;
}

#[tokio::test]
async fn deployment_registration_skips_a_case_insensitive_name_collision() {
    let storage = Rustfs::start().await;
    let api = Api::start(editable_config().await).await;
    let profile = Uuid::new_v4();
    let initial = read(&api, profile).await;
    let mut add = external(&storage, &initial["revision"]);
    add["name"] = json!("workshop library");
    let before = save(&api, Some(profile), add, 200).await;

    let restarted = Api::start_on(api.database.clone(), storage.config()).await;
    let after = read(&restarted, profile).await;
    let locations = after["locations"].as_array().unwrap();
    assert_eq!(locations.len(), 2);
    assert_eq!(locations[0]["id"], before["locations"][0]["id"]);
    assert_eq!(locations[0]["is_default"], true);
    assert_eq!(locations[1]["name"], "Workshop Library 2");
    assert_eq!(locations[1]["is_default"], false);
}

#[tokio::test]
async fn correcting_an_unused_deployment_assigns_a_new_identity() {
    let storage = Rustfs::start().await;
    let profile = Uuid::new_v4();
    let wrong = Api::start(storage.missing_bucket_config()).await;
    let before = read(&wrong, profile).await;
    let stale = &before["locations"][0]["id"];
    owner_sql!(
        wrong.pool(),
        sqlx::query(
            "update project_storage_locations set revision_rules=$1 where kind='deployment'"
        )
        .bind(sqlx::types::Json(json!({"version": Uuid::new_v4()}))),
        execute
    )
    .unwrap();
    let fixed = Api::start_on(wrong.database.clone(), storage.config()).await;
    let after = read(&fixed, profile).await;
    assert_ne!(*stale, after["locations"][0]["id"]);
    assert_eq!(after["locations"][0]["is_default"], true);
    assert_eq!(after["locations"][0]["available"], true);
    let cleared: sqlx::types::Json<Value> = owner_sql!(
        fixed.pool(),
        sqlx::query_scalar(
            "select revision_rules from project_storage_locations where kind='deployment'",
        ),
        fetch_one
    )
    .unwrap();
    assert_eq!(cleared.0, json!({}));
    let old = form(Uuid::new_v4(), "Model", SOURCE, fixture())
        .text("location_id", stale.as_str().unwrap().to_owned());
    response_json(fixed.import(profile, old).await, 409).await;
}

#[tokio::test]
async fn restoring_the_deployment_destination_recovers_an_existing_project_after_restart() {
    let storage = Rustfs::start().await;
    let profile = Uuid::new_v4();
    let seed = Api::start(storage.config()).await;
    let project = response_json(
        seed.import(profile, form(Uuid::new_v4(), "Existing", SOURCE, fixture()))
            .await,
        201,
    )
    .await;
    let initial = read(&seed, profile).await;
    let database = seed.database.clone();
    drop(seed);
    let wrong = Api::start_on(database.clone(), storage.missing_bucket_config()).await;
    let download = download_path(&project);
    response_json(wrong.get(&download, Some(profile)).await, 503).await;
    drop(wrong);

    let restored = Api::start_on(database, storage.config()).await;
    assert_eq!(read(&restored, profile).await, initial);
    assert_roundtrip(restored.get(&download, Some(profile)).await).await;
}

#[tokio::test]
async fn restarting_keeps_an_external_destination_and_its_original_import_receipt() {
    let storage = Rustfs::start().await;
    let key = key_file().await;
    let profile = Uuid::new_v4();
    let seed = Api::start(config_with_key(&key, None).await).await;
    let initial = read(&seed, profile).await;
    let configured = save(
        &seed,
        Some(profile),
        external(&storage, &initial["revision"]),
        200,
    )
    .await;
    let location = &configured["locations"][0];
    assert_eq!(location["kind"], "external");
    assert_eq!(location["is_default"], true);
    let receipt = Uuid::new_v4();
    let bytes = fixture();
    let upload = || form(receipt, "Existing", SOURCE, bytes.clone());
    let saved = response_json(seed.import(profile, upload()).await, 201).await;
    assert_eq!(saved["location_id"], location["id"]);
    let database = seed.database.clone();
    drop(seed);
    let restarted = Api::start_on(database, config_with_key(&key, None).await).await;
    assert_eq!(
        response_json(restarted.import(profile, upload()).await, 200).await,
        saved
    );
    originals::assert_bytes(&restarted, profile, &saved, &bytes).await;
}

async fn external_destination_record(pool: &Pool) -> String {
    let (name, endpoint, bucket, region, encrypted, rules): (
        String,
        String,
        String,
        String,
        Vec<u8>,
        sqlx::types::Json<Value>,
    ) = owner_sql!(
        pool,
        sqlx::query_as(
            "select name, endpoint, bucket, region, credentials, revision_rules
             from project_storage_locations where kind='external'",
        ),
        fetch_one
    )
    .unwrap();
    json!([
        name,
        endpoint,
        bucket,
        region,
        String::from_utf8_lossy(&encrypted),
        hex::encode(&encrypted),
        rules.0
    ])
    .to_string()
}

#[tokio::test]
async fn registers_external_without_replacing_bundled_and_encrypts_credentials() {
    let storage = Rustfs::start().await;
    let keys = tempdir().await;
    tokio::fs::write(keys.path().join("access-key"), "not-used")
        .await
        .unwrap();
    tokio::fs::write(keys.path().join("secret-key"), "not-used")
        .await
        .unwrap();
    let key = key_file().await;
    let api = Api::start(config_with_key(&key, Some(&keys)).await).await;
    let profile = Uuid::new_v4();
    let bundled = read(&api, profile).await;
    assert_eq!(bundled["locations"][0]["kind"], "bundled");
    assert_eq!(bundled["can_add_s3"], true);
    let saved = save(
        &api,
        Some(profile),
        external(&storage, &bundled["revision"]),
        200,
    )
    .await;
    assert_ne!(bundled["revision"], saved["revision"]);
    assert_eq!(saved["locations"].as_array().unwrap().len(), 2);
    assert_eq!(saved["locations"][0]["is_default"], true);
    let studio = &saved["locations"][1];
    assert_eq!(studio["kind"], "external");
    assert_eq!(studio["is_default"], false);
    assert_eq!(
        studio["external"],
        json!({"endpoint":storage.server.endpoint,"bucket":storage.bucket,"region":"us-east-1"})
    );
    assert_eq!(studio["available"], true);
    let persisted = external_destination_record(api.pool()).await;
    for credential in [&storage.server.access, &storage.server.secret] {
        assert!(!saved.to_string().contains(credential)); // allow-text-assert: storage credentials are secrets
        assert!(!persisted.contains(credential));
        assert!(!persisted.contains(&hex::encode(credential)));
    }
    let config = config_with_key(&key, Some(&keys)).await;
    let other_instance = Api::start_on(api.database.clone(), config).await;
    assert_eq!(read(&other_instance, Uuid::new_v4()).await, saved);
    response_json(
        other_instance
            .import(
                profile,
                form(Uuid::new_v4(), "Desk bracket", SOURCE, fixture())
                    .text("location_id", studio["id"].as_str().unwrap().to_owned()),
            )
            .await,
        201,
    )
    .await;
    assert_blob_storage(&storage).await;
}

#[tokio::test]
async fn invalid_connections_and_stale_edits_do_not_replace_settings() {
    let storage = Rustfs::start().await;
    let api = Api::start(editable_config().await).await;
    let profile = Uuid::new_v4();
    let current = read(&api, profile).await;
    let mut bad = external(&storage, &current["revision"]);
    let missing = storage.missing_bucket();
    for (field, wrong) in [
        ("bucket", missing.as_str()),
        ("secret_access_key", "definitely-not-the-secret"),
    ] {
        bad[field] = json!(wrong);
        let error = save(&api, Some(profile), bad.clone(), 422)
            .await
            .to_string();
        for input in [&storage.server.access, &storage.server.secret, wrong] {
            assert!(!error.contains(input));
        }
        bad = external(&storage, &current["revision"]);
    }
    assert_eq!(read(&api, profile).await, current);
    bad["revision"] = json!(Uuid::new_v4());
    save(&api, Some(profile), bad, 409).await;
    assert_eq!(read(&api, profile).await, current);
}

#[tokio::test]
async fn recovers_credentials_for_the_same_location_without_retargeting() {
    let storage = Rustfs::start().await;
    let api = Api::start(editable_config().await).await;
    let profile = Uuid::new_v4();
    let current = read(&api, profile).await;
    save(
        &api,
        Some(profile),
        external(&storage, &current["revision"]),
        200,
    )
    .await;
    let project = response_json(
        api.import(
            profile,
            form(Uuid::new_v4(), "Desk bracket", SOURCE, fixture()),
        )
        .await,
        201,
    )
    .await;
    let other_profile = Uuid::new_v4();
    let locked = read(&api, other_profile).await;
    assert_eq!(locked["locations"][0]["in_use"], true);
    let rotation = json!({"action":"rotate","revision":locked["revision"],"id":project["location_id"],
        "access_key_id":storage.server.access,"secret_access_key":storage.server.secret});
    let mut different = rotation.clone();
    different["bucket"] = json!(storage.missing_bucket());
    save(&api, Some(other_profile), different, 422).await;

    let restarted = Api::start_on(api.database.clone(), editable_config().await).await;
    let unavailable = read(&restarted, other_profile).await;
    assert_eq!(unavailable["locations"][0]["kind"], "external");
    assert_eq!(
        unavailable["locations"][0]["external"],
        locked["locations"][0]["external"]
    );
    assert_eq!(unavailable["locations"][0]["available"], false);
    let download = format!(
        "/{}/revisions/{}/download",
        project["id"].as_str().unwrap(),
        project["revision_id"].as_str().unwrap()
    );
    response_json(restarted.get(&download, Some(profile)).await, 503).await;
    let rotated = save(&restarted, Some(other_profile), rotation, 200).await;
    assert_eq!(rotated["locations"][0]["id"], project["location_id"]);
    assert_eq!(rotated["locations"][0]["available"], true);
    assert_eq!(restarted.get(&download, Some(profile)).await.status(), 200);
}

#[tokio::test]
async fn rejects_stale_or_invalid_settings_without_contacting_an_endpoint_and_never_follows_redirects()
 {
    use axum::http::{HeaderValue, StatusCode, header};
    use std::sync::atomic::{AtomicUsize, Ordering};

    let contacted = Arc::new(AtomicUsize::new(0));
    let followed = Arc::new(AtomicUsize::new(0));
    let redirect = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let target = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", redirect.local_addr().unwrap());
    let location =
        HeaderValue::from_str(&format!("http://{}", target.local_addr().unwrap())).unwrap();
    let hits = contacted.clone();
    let redirects = tokio::spawn(
        axum::serve(
            redirect,
            axum::Router::new().fallback(move || {
                hits.fetch_add(1, Ordering::SeqCst);
                let location = location.clone();
                async move {
                    (
                        StatusCode::TEMPORARY_REDIRECT,
                        [(header::LOCATION, location)],
                    )
                }
            }),
        )
        .into_future(),
    );
    let hits = followed.clone();
    let targets = tokio::spawn(
        axum::serve(
            target,
            axum::Router::new().fallback(move || {
                hits.fetch_add(1, Ordering::SeqCst);
                async { StatusCode::OK }
            }),
        )
        .into_future(),
    );
    let api = Api::start(editable_config().await).await;
    let profile = Uuid::new_v4();
    let current = read(&api, profile).await;
    let mut draft = json!({
        "action":"add_s3", "name":"Remote","revision":Uuid::new_v4().to_string(), "endpoint": endpoint,
        "access_key_id":"test-key", "secret_access_key":"test-secret", "bucket":"redirect-test",
        "region":"us-east-1"
    });
    save(&api, Some(profile), draft.clone(), 409).await;
    draft["revision"] = current["revision"].clone();
    for invalid in [
        format!("{endpoint}/nested/.."),
        format!("{endpoint}/?"),
        format!("{endpoint}/#"),
        format!("{endpoint}\n"),
        format!("http://@{}", &endpoint["http://".len()..]),
    ] {
        draft["endpoint"] = json!(invalid);
        save(&api, Some(profile), draft.clone(), 422).await;
    }
    assert_eq!(contacted.load(Ordering::SeqCst), 0);
    draft["endpoint"] = json!(endpoint);
    save(&api, Some(profile), draft, 422).await;
    assert!(contacted.load(Ordering::SeqCst) > 0);
    assert_eq!(followed.load(Ordering::SeqCst), 0);
    redirects.abort();
    targets.abort();
}

#[tokio::test]
async fn a_default_change_never_redirects_an_import_and_removal_respects_active_writers() {
    let storage = Rustfs::start().await;
    let destination = Rustfs::start().await;
    let (relay, relay_task, putting, resume) =
        gated_rustfs_relay(storage.server.endpoint.clone(), reqwest::Method::PUT).await;
    let api = Api::start(editable_config().await).await;
    let profile = Uuid::new_v4();
    let current = read(&api, profile).await;
    let mut first = external(&storage, &current["revision"]);
    first["endpoint"] = json!(relay);
    let first = save(&api, Some(profile), first, 200).await;
    let original = &first["locations"][0]["id"];
    let mut next = external(&destination, &first["revision"]);
    next["name"] = json!("New");
    let added = save(&api, Some(profile), next, 200).await;
    let id = &added["locations"][1]["id"];
    let request = || {
        form(Uuid::new_v4(), "Desk bracket", SOURCE, fixture())
            .text("location_id", original.as_str().unwrap().to_owned())
    };
    let (upload, ()) = tokio::join!(api.import(profile, request()), async {
        tokio::time::timeout(Duration::from_secs(10), putting.notified())
            .await
            .unwrap();
        let changed = save(
            &api,
            Some(profile),
            json!({
                "action":"make_default","revision":added["revision"],"id":id
            }),
            200,
        )
        .await;
        save(
            &api,
            Some(profile),
            json!({
                "action":"remove","revision":changed["revision"],"id":original
            }),
            409,
        )
        .await;
        resume.notify_one();
    },);
    let first_project = response_json(upload, 201).await;
    assert_eq!(first_project["location_id"], *original);
    assert_blob_storage(&storage).await;
    let other = form(Uuid::new_v4(), "New", SOURCE, fixture());
    assert_eq!(
        response_json(api.import(profile, other).await, 201).await["location_id"],
        *id
    );
    assert_roundtrip(api.get(&download_path(&first_project), Some(profile)).await).await;
    let objects = destination
        .s3
        .list_objects_v2()
        .bucket(&destination.bucket)
        .prefix("parts/sha256/")
        .send()
        .await
        .unwrap();
    assert_eq!(objects.contents().len(), PARTS.len());
    relay_task.abort();
}

#[tokio::test]
async fn a_settings_edit_during_validation_rejects_the_stale_addition() {
    let storage = Rustfs::start().await;
    let api = Api::start(editable_config().await).await;
    let profile = Uuid::new_v4();
    let initial = read(&api, profile).await;
    let initial = save(
        &api,
        Some(profile),
        external(&storage, &initial["revision"]),
        200,
    )
    .await;
    let (relay, relay_task, probing, resume) =
        gated_rustfs_relay(storage.server.endpoint.clone(), reqwest::Method::HEAD).await;
    let mut candidate = external(&storage, &initial["revision"]);
    candidate["endpoint"] = json!(relay);
    candidate["name"] = json!("New");
    tokio::join!(save(&api, Some(profile), candidate, 409), async {
        tokio::time::timeout(Duration::from_secs(5), probing.notified())
            .await
            .unwrap();
        save(&api, Some(profile),json!({
            "action":"rename","revision":initial["revision"],"id":initial["locations"][0]["id"],"name":"Renamed"
        }),200).await;
        resume.notify_one();
    });
    let locked = read(&api, profile).await;
    assert_ne!(locked["revision"], initial["revision"]);
    assert_eq!(locked["locations"].as_array().unwrap().len(), 1);
    assert_eq!(locked["locations"][0]["name"], "Renamed");
    relay_task.abort();
}

#[tokio::test]
async fn encrypted_credentials_do_not_open_under_a_different_destination() {
    let storage = Rustfs::start().await;
    let api = Api::start(editable_config().await).await;
    let profile = Uuid::new_v4();
    let initial = read(&api, profile).await;
    save(
        &api,
        Some(profile),
        external(&storage, &initial["revision"]),
        200,
    )
    .await;
    owner_sql!(
        api.pool(),
        sqlx::query("update project_storage_locations set region = 'us-west-2'"),
        execute
    )
    .unwrap();
    let mismatched = read(&api, profile).await;
    assert_eq!(
        mismatched["locations"][0]["external"]["region"],
        "us-west-2"
    );
    assert_eq!(mismatched["locations"][0]["available"], false);
}

// Do not hold a working inventory or manifest read in place of the
// immutable download a move or restore test intends to interrupt.
fn matches_gate(request: &axum::extract::Request, method: &reqwest::Method) -> bool {
    request.method() == method
        && (method == reqwest::Method::HEAD || addresses_part(request.uri().path()))
}

type Relay = (
    String,
    tokio::task::JoinHandle<()>,
    Arc<tokio::sync::Notify>,
    Arc<tokio::sync::Notify>,
);

pub(super) async fn gated_rustfs_relay(upstream: String, method: reqwest::Method) -> Relay {
    gated_relay(upstream, move |request| matches_gate(request, &method)).await
}

pub(super) async fn gated_relay(
    upstream: String,
    matches: impl Fn(&axum::extract::Request) -> bool + Clone + Send + Sync + 'static,
) -> Relay {
    use axum::extract::Request;
    use axum::http::header;
    use axum::response::IntoResponse;
    use std::sync::atomic::{AtomicBool, Ordering};
    let listening = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listening.local_addr().unwrap());
    let client = Client::new();
    let writing = Arc::new(tokio::sync::Notify::new());
    let writing_now = writing.clone();
    let resume = Arc::new(tokio::sync::Notify::new());
    let proceed = resume.clone();
    let first = Arc::new(AtomicBool::new(true));
    let app = axum::Router::new().fallback(move |request: Request| {
        let client = client.clone();
        let upstream = upstream.clone();
        let writing = writing_now.clone();
        let proceed = proceed.clone();
        let gate = matches(&request) && first.swap(false, Ordering::SeqCst);
        async move {
            let (mut parts, body) = request.into_parts();
            let body = axum::body::to_bytes(body, 1024 * 1024).await.unwrap();
            parts.headers.remove(header::TRANSFER_ENCODING);
            let response = client
                .request(parts.method, format!("{upstream}{}", parts.uri))
                .headers(parts.headers)
                .body(body)
                .send()
                .await
                .unwrap();
            let status = response.status();
            let headers = response.headers().clone();
            let body = response.bytes().await.unwrap();
            if gate {
                assert!(status.is_success(), "relay request failed: {status}");
                writing.notify_one();
                proceed.notified().await;
            }
            (status, headers, body).into_response()
        }
    });
    let task = tokio::spawn(async move { axum::serve(listening, app).await.unwrap() });
    (url, task, writing, resume)
}
