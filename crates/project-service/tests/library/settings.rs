use super::*;

fn key_file() -> tempfile::NamedTempFile {
    let mut key = tempfile::NamedTempFile::new().unwrap();
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes).unwrap();
    writeln!(key, "{}", hex::encode(bytes)).unwrap();
    key
}

fn editable_config(key: &tempfile::NamedTempFile) -> Config {
    Config::from_lookup(|name| {
        (name == "PROJECT_STORAGE_SETTINGS_KEY_FILE")
            .then(|| key.path().to_str().unwrap().to_owned())
    })
    .unwrap()
}

fn settings_url(api: &Api) -> String {
    api.endpoint
        .replace("/projects/library", "/projects/storage/settings")
}

async fn read(api: &Api, profile: Uuid) -> Value {
    let response = api
        .client
        .get(settings_url(api))
        .header("X-Prism3D-Profile", profile.to_string())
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

async fn save(api: &Api, profile: Option<Uuid>, body: Value, status: u16) -> Value {
    let mut request = api.client.put(settings_url(api)).json(&body);
    if let Some(profile) = profile {
        request = request.header("X-Prism3D-Profile", profile.to_string());
    }
    response_json(request.send().await.unwrap(), status).await
}

fn external(storage: &Rustfs, revision: &Value) -> Value {
    json!({
        "mode": "external",
        "revision": revision,
        "endpoint": format!("{}/", storage.endpoint),
        "bucket": BUCKET,
        "region": "us-east-1",
        "access_key_id": storage.access,
        "secret_access_key": storage.secret,
    })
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
    save(&api, None, json!({"mode":"bundled","revision":"old"}), 401).await;
    let current = read(&api, profile).await;
    assert_eq!(current["mode"], "unavailable");
    assert_eq!(current["can_configure"], false);

    let key = key_file();
    for (name, expected_mode) in [("PROJECT_S3_BUCKET", "managed"), ("unused", "unavailable")] {
        let config = Config::from_lookup(|key_name| match key_name {
            "PROJECT_STORAGE_SETTINGS_KEY_FILE" => Some(key.path().to_str().unwrap().to_owned()),
            "PROJECT_S3_ACCESS_KEY_ID" | "PROJECT_S3_SECRET_ACCESS_KEY" => Some("not-used".into()),
            field if field == name => Some(BUCKET.into()),
            _ => None,
        })
        .unwrap();
        let api = Api::start(config).await;
        let current = read(&api, profile).await;
        assert_eq!(current["mode"], expected_mode);
        assert_eq!(current["can_configure"], false);
        save(
            &api,
            Some(profile),
            json!({"mode":"bundled","revision":current["revision"]}),
            403,
        )
        .await;
    }
}

#[tokio::test]
async fn switches_before_import_and_keeps_only_encrypted_credentials_in_postgres() {
    let storage = Rustfs::start().await;
    let keys = tempfile::tempdir().unwrap();
    tokio::fs::write(keys.path().join("access-key"), "not-used")
        .await
        .unwrap();
    tokio::fs::write(keys.path().join("secret-key"), "not-used")
        .await
        .unwrap();
    let key = key_file();
    let config = || {
        Config::from_lookup(|name| match name {
            "PROJECT_BUILTIN_S3_CREDENTIALS_DIR" => Some(keys.path().to_str().unwrap().into()),
            "PROJECT_STORAGE_SETTINGS_KEY_FILE" => Some(key.path().to_str().unwrap().into()),
            _ => None,
        })
        .unwrap()
    };
    let api = Api::start(config()).await;
    let profile = Uuid::new_v4();
    let bundled = read(&api, profile).await;
    assert_eq!(bundled["mode"], "bundled");
    assert_eq!(bundled["can_configure"], true);
    let saved = save(
        &api,
        Some(profile),
        external(&storage, &bundled["revision"]),
        200,
    )
    .await;
    assert_ne!(bundled["revision"], saved["revision"]);
    assert_eq!(
        saved,
        json!({
            "mode": "external", "can_configure": true, "destination_locked": false,
            "revision": saved["revision"], "has_credentials": true,
            "external": {"endpoint": storage.endpoint, "bucket":BUCKET,"region":"us-east-1"}
        })
    );
    let restored = save(
        &api,
        Some(profile),
        json!({"mode": "bundled", "revision": saved["revision"]}),
        200,
    )
    .await;
    assert_eq!(restored["mode"], "bundled");
    assert_eq!(restored["has_credentials"], false);
    assert!(restored["external"].is_null());
    let saved = save(
        &api,
        Some(profile),
        external(&storage, &restored["revision"]),
        200,
    )
    .await;
    let persisted: String =
        sqlx::query_scalar("select to_jsonb(s)::text from project_storage_settings s")
            .fetch_one(api.pool())
            .await
            .unwrap();
    for credential in [&storage.access, &storage.secret] {
        assert!(!persisted.contains(credential));
        assert!(!persisted.contains(&hex::encode(credential)));
    }
    let other_instance = Api::start_on(api.postgres.clone(), config()).await;
    assert_eq!(read(&other_instance, Uuid::new_v4()).await, saved);
    response_json(
        other_instance
            .import(
                profile,
                form(Uuid::new_v4(), "Desk bracket", SOURCE, fixture()),
            )
            .await,
        201,
    )
    .await;
    assert_blob_storage(&storage.s3).await;
}

#[tokio::test]
async fn invalid_connections_and_stale_edits_do_not_replace_settings() {
    let storage = Rustfs::start().await;
    let key = key_file();
    let api = Api::start(editable_config(&key)).await;
    let profile = Uuid::new_v4();
    let current = read(&api, profile).await;
    let mut bad = external(&storage, &current["revision"]);
    for (field, wrong) in [
        ("bucket", "missing-bucket"),
        ("secret_access_key", "definitely-not-the-secret"),
    ] {
        bad[field] = json!(wrong);
        let error = save(&api, Some(profile), bad.clone(), 422)
            .await
            .to_string();
        for input in [&storage.access, &storage.secret, wrong] {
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
async fn import_locks_the_destination_workshop_wide_but_credentials_can_be_recovered() {
    let storage = Rustfs::start().await;
    let key = key_file();
    let api = Api::start(editable_config(&key)).await;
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
    assert_eq!(locked["destination_locked"], true);
    save(
        &api,
        Some(other_profile),
        json!({"mode":"bundled","revision":locked["revision"]}),
        409,
    )
    .await;
    let mut different = external(&storage, &locked["revision"]);
    different["bucket"] = json!("not-the-configured-bucket");
    save(&api, Some(other_profile), different, 409).await;

    let replacement = key_file();
    let restarted = Api::start_on(api.postgres.clone(), editable_config(&replacement)).await;
    let unavailable = read(&restarted, other_profile).await;
    assert_eq!(unavailable["mode"], "external");
    assert_eq!(unavailable["external"], locked["external"]);
    assert_eq!(unavailable["has_credentials"], false);
    let download = format!(
        "/{}/revisions/{}/download",
        project["id"].as_str().unwrap(),
        project["revision_id"].as_str().unwrap()
    );
    response_json(restarted.get(&download, Some(profile)).await, 503).await;
    let rotated = save(
        &restarted,
        Some(other_profile),
        external(&storage, &unavailable["revision"]),
        200,
    )
    .await;
    assert_eq!(rotated["mode"], "external");
    assert_eq!(rotated["destination_locked"], true);
    assert_eq!(rotated["has_credentials"], true);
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
    let key = key_file();
    let api = Api::start(editable_config(&key)).await;
    let profile = Uuid::new_v4();
    let current = read(&api, profile).await;
    let mut draft = json!({
        "mode":"external", "revision":Uuid::new_v4().to_string(), "endpoint": endpoint,
        "access_key_id":"test-key", "secret_access_key":"test-secret", "bucket":BUCKET,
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
async fn an_upload_to_the_previous_destination_cannot_publish_after_a_switch() {
    let storage = Rustfs::start().await;
    const NEXT_BUCKET: &str = "projects-next";
    storage
        .s3
        .create_bucket()
        .bucket(NEXT_BUCKET)
        .send()
        .await
        .unwrap();
    let (relay, relay_task, putting, resume) =
        gated_rustfs_relay(storage.endpoint.clone(), reqwest::Method::PUT).await;
    let key = key_file();
    let api = Api::start(editable_config(&key)).await;
    let profile = Uuid::new_v4();
    let current = read(&api, profile).await;
    let mut first = external(&storage, &current["revision"]);
    first["endpoint"] = json!(relay);
    let first = save(&api, Some(profile), first, 200).await;
    let import_id = Uuid::new_v4();
    let request = || form(import_id, "Desk bracket", SOURCE, fixture());
    let (upload, ()) = tokio::join!(api.import(profile, request()), async {
        tokio::time::timeout(Duration::from_secs(10), putting.notified())
            .await
            .unwrap();
        let mut next = external(&storage, &first["revision"]);
        next["bucket"] = json!(NEXT_BUCKET);
        save(&api, Some(profile), next, 200).await;
        resume.notify_one();
    },);
    response_json(upload, 409).await;
    assert_eq!(read(&api, profile).await["destination_locked"], false);
    assert_eq!(
        response_json(api.get("", Some(profile)).await, 200).await["projects"],
        json!([])
    );
    response_json(api.import(profile, request()).await, 201).await;
    let objects = storage
        .s3
        .list_objects_v2()
        .bucket(NEXT_BUCKET)
        .send()
        .await
        .unwrap();
    assert_eq!(objects.contents().len(), PARTS.len() - 1);
    relay_task.abort();
}

#[tokio::test]
async fn a_first_import_can_lock_the_destination_while_settings_are_validating_another_store() {
    let storage = Rustfs::start().await;
    let key = key_file();
    let api = Api::start(editable_config(&key)).await;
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
        gated_rustfs_relay(storage.endpoint.clone(), reqwest::Method::HEAD).await;
    let mut candidate = external(&storage, &initial["revision"]);
    candidate["endpoint"] = json!(relay);
    tokio::join!(save(&api, Some(profile), candidate, 409), async {
        tokio::time::timeout(Duration::from_secs(5), probing.notified())
            .await
            .unwrap();
        let upload = form(Uuid::new_v4(), "Desk bracket", SOURCE, fixture());
        response_json(api.import(profile, upload).await, 201).await;
        resume.notify_one();
    });
    let locked = read(&api, profile).await;
    assert_eq!(locked["revision"], initial["revision"]);
    assert_eq!(locked["external"], initial["external"]);
    assert_eq!(locked["destination_locked"], true);
    relay_task.abort();
}

#[tokio::test]
async fn encrypted_credentials_do_not_open_under_a_different_destination() {
    let storage = Rustfs::start().await;
    let key = key_file();
    let api = Api::start(editable_config(&key)).await;
    let profile = Uuid::new_v4();
    let initial = read(&api, profile).await;
    save(
        &api,
        Some(profile),
        external(&storage, &initial["revision"]),
        200,
    )
    .await;
    sqlx::query("update project_storage_settings set region = 'us-west-2'")
        .execute(api.pool())
        .await
        .unwrap();
    let mismatched = read(&api, profile).await;
    assert_eq!(mismatched["external"]["region"], "us-west-2");
    assert_eq!(mismatched["has_credentials"], false);
}

pub(super) async fn gated_rustfs_relay(
    upstream: String,
    method: reqwest::Method,
) -> (
    String,
    tokio::task::JoinHandle<()>,
    Arc<tokio::sync::Notify>,
    Arc<tokio::sync::Notify>,
) {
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
        let gate = request.method() == method && first.swap(false, Ordering::SeqCst);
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
