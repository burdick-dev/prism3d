//! The bundled Library API, backed by a disposable Projects database and RustFS.

#[macro_use]
#[path = "support/database.rs"]
mod database;

#[path = "library/artifacts.rs"]
mod artifacts;
#[path = "library/credit.rs"]
mod credit;
#[path = "library/design_links.rs"]
mod design_links;
#[path = "library/designs.rs"]
mod designs;
#[path = "library/external.rs"]
mod external;
#[path = "library/from_revision.rs"]
mod from_revision;
#[path = "library/grouped.rs"]
mod grouped;
#[cfg(any(target_os = "linux", target_os = "macos"))]
#[path = "library/inbox.rs"]
mod inbox;
#[path = "library/lineage.rs"]
mod lineage;
#[path = "library/local.rs"]
mod local;
#[path = "library/local_lifecycle.rs"]
mod local_lifecycle;
#[cfg(any(target_os = "linux", target_os = "macos"))]
#[path = "library/managed_previews.rs"]
mod managed_previews;
#[cfg(any(target_os = "linux", target_os = "macos"))]
#[path = "library/managed_s3.rs"]
mod managed_s3;
#[path = "library/mesh.rs"]
mod mesh;
#[path = "library/moves.rs"]
mod moves;
#[path = "library/originals.rs"]
mod originals;
#[path = "library/presentation.rs"]
mod presentation;
#[path = "library/protection.rs"]
mod protection;
#[path = "library/removal.rs"]
mod removal;
#[path = "library/revisions.rs"]
mod revisions;
#[path = "library/settings.rs"]
mod settings;
#[path = "library/snapshot_export.rs"]
mod snapshot_export;
#[path = "library/snapshots.rs"]
mod snapshots;
#[path = "library/usage.rs"]
mod usage;
#[path = "library/working.rs"]
mod working;

use std::collections::BTreeMap;
use std::io::{Cursor, Read, Write};
use std::sync::{Arc, Weak};
use std::time::Duration;

use aws_sdk_s3::Client as S3;
use aws_sdk_s3::config::{BehaviorVersion, Credentials, Region};
use aws_sdk_s3::primitives::ByteStream;
use axum::body::{Body, to_bytes};
use axum::http::Request;
use database::OwnerDatabase;
use project_service::{Cleanup, Config, Pool, Staging, start_database};
use reqwest::multipart::{Form, Part};
use reqwest::{Client, Response};
use serde_json::{Value, json};
use testcontainers::core::wait::HttpWaitStrategy;
use testcontainers::core::{IntoContainerPort, WaitFor};
use testcontainers::runners::AsyncRunner;
use testcontainers::{ContainerAsync, GenericImage, ImageExt};
use tokio::sync::Mutex;
use tower::ServiceExt;
use uuid::Uuid;
use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};

const SOURCE: &str = "https://Models.Example:8443/listing?id=12#files";
const FILE_NAME: &str = "café print.3mf";
const LIBRARY_PATH: &str = "/api/projects/library";
const PARTS: &[(&str, &str)] = &[
    ("[Content_Types].xml", "<Types/>"),
    ("_rels/.rels", "<Relationships/>"),
    ("3D/model.model", "<model/>"),
    ("Metadata/plate.config", "<config/>"),
    ("Metadata/same.config", "<config/>"),
];

struct RustfsServer {
    _container: ContainerAsync<GenericImage>,
    endpoint: String,
    access: String,
    secret: String,
}

impl RustfsServer {
    async fn shared() -> Arc<Self> {
        // Only live fixtures own the container. Its buckets leave with the last fixture.
        static SERVER: Mutex<Weak<RustfsServer>> = Mutex::const_new(Weak::new());
        let mut cached = SERVER.lock().await;
        if let Some(server) = cached.upgrade() {
            return server;
        }
        let server = Arc::new(Self::start().await);
        *cached = Arc::downgrade(&server);
        server
    }

    async fn start() -> Self {
        let access = Uuid::new_v4().simple().to_string();
        let secret = Uuid::new_v4().simple().to_string();
        let container = GenericImage::new(
            "rustfs/rustfs",
            "1.0.7@sha256:69bd3c4d8d79b74723bfd68c9fbd9085155d4d4b44a5a136d87502f3075cc68c",
        )
        .with_exposed_port(9000.tcp())
        .with_wait_for(WaitFor::http(
            HttpWaitStrategy::new("/health/ready")
                .with_port(9000.tcp())
                .with_expected_status_code(200_u16),
        ))
        .with_env_var("RUSTFS_ACCESS_KEY", &access)
        .with_env_var("RUSTFS_SECRET_KEY", &secret)
        .start()
        .await
        .expect("start disposable RustFS");
        let port = container.get_host_port_ipv4(9000).await.unwrap();
        Self {
            _container: container,
            endpoint: format!("http://127.0.0.1:{port}"),
            access,
            secret,
        }
    }
}

struct Rustfs {
    s3: S3,
    bucket: String,
    server: Arc<RustfsServer>,
}

impl Rustfs {
    async fn start() -> Self {
        let server = RustfsServer::shared().await;
        // Each Tokio test has its own runtime, so don't share the client's connection pool.
        let credentials = Credentials::new(&server.access, &server.secret, None, None, "fixture");
        let s3 = S3::from_conf(
            aws_sdk_s3::Config::builder()
                .behavior_version(BehaviorVersion::latest())
                .region(Region::new("us-east-1"))
                .credentials_provider(credentials)
                .endpoint_url(&server.endpoint)
                .force_path_style(true)
                .build(),
        );
        let bucket = format!("projects-{}", Uuid::new_v4().simple());
        s3.create_bucket().bucket(&bucket).send().await.unwrap();
        Self { s3, bucket, server }
    }

    fn config(&self) -> Config {
        self.config_at(&self.server.endpoint)
    }

    fn missing_bucket(&self) -> String {
        format!("{}-missing", self.bucket)
    }

    fn missing_bucket_config(&self) -> Config {
        self.config_with_folders(
            &self.missing_bucket(),
            &self.server.endpoint,
            json!({}),
            json!({}),
        )
    }

    fn config_at(&self, endpoint: &str) -> Config {
        self.config_with_roots(endpoint, json!({}))
    }

    fn config_with_roots(&self, endpoint: &str, roots: Value) -> Config {
        self.config_with_folders(&self.bucket, endpoint, roots, json!({}))
    }

    fn config_with_folders(
        &self,
        bucket: &str,
        endpoint: &str,
        roots: Value,
        folders: Value,
    ) -> Config {
        Config::from_lookup(|key| {
            Some(
                match key {
                    "PROJECT_S3_BUCKET" => bucket,
                    "PROJECT_S3_ENDPOINT" => endpoint,
                    "PROJECT_S3_ACCESS_KEY_ID" => &self.server.access,
                    "PROJECT_S3_SECRET_ACCESS_KEY" => &self.server.secret,
                    "PROJECT_STORAGE_ROOTS" => return Some(roots.to_string()),
                    "PROJECT_SUPPORT_FOLDERS" => return Some(folders.to_string()),
                    _ => return None,
                }
                .to_owned(),
            )
        })
        .unwrap()
    }
}

#[tokio::test]
async fn overlapping_rustfs_fixtures_share_a_server_but_isolate_the_same_key() {
    let first = Rustfs::start().await;
    overwrite_blob(&first, "parts/probe", ByteStream::from_static(b"first")).await;
    let second = Rustfs::start().await;
    assert_eq!(first.server.endpoint, second.server.endpoint);
    let listing = second
        .s3
        .list_objects_v2()
        .bucket(&second.bucket)
        .send()
        .await
        .unwrap();
    assert!(listing.contents().is_empty());

    overwrite_blob(&second, "parts/probe", ByteStream::from_static(b"second")).await;
    assert_eq!(working::object(&first, "parts", "probe").await, b"first");
    drop(first);
    assert_eq!(working::object(&second, "parts", "probe").await, b"second");
}

struct Api {
    database: Arc<OwnerDatabase>,
    router: axum::Router,
    cleanup: Cleanup,
    staging: Staging,
    server: tokio::task::JoinHandle<Result<(), std::io::Error>>,
    endpoint: String,
    client: Client,
}

impl Api {
    async fn start(config: Config) -> Self {
        Self::start_on(Arc::new(OwnerDatabase::migrated().await), config).await
    }

    async fn start_on(database: Arc<OwnerDatabase>, config: Config) -> Self {
        let (listener, router, staging) =
            start_database(&database.database, "127.0.0.1:0".parse().unwrap(), config)
                .await
                .unwrap();
        Self {
            database,
            router: router.clone(),
            cleanup: staging.cleanup.clone(),
            staging,
            endpoint: format!("http://{}{LIBRARY_PATH}", listener.local_addr().unwrap()),
            server: tokio::spawn(async move { axum::serve(listener, router).await }),
            client: Client::builder()
                .timeout(Duration::from_secs(20))
                .build()
                .unwrap(),
        }
    }

    fn pool(&self) -> &Pool {
        &self.database.pool
    }

    fn project_request(
        &self,
        method: reqwest::Method,
        project: Uuid,
        resource: &str,
    ) -> reqwest::RequestBuilder {
        let url = format!("{}/{project}/{resource}", self.endpoint);
        self.client.request(method, url)
    }

    async fn request_in_process(&self, request: Request<Body>, max_bytes: usize) -> Response {
        // Use the real routes and middleware without sending private IDs over plaintext HTTP.
        let response = self.router.clone().oneshot(request).await.unwrap();
        let (parts, body) = response.into_parts();
        let bytes = to_bytes(body, max_bytes).await.unwrap();
        axum::http::Response::from_parts(parts, bytes).into()
    }

    async fn prepare_directory(&self, project: Uuid, profile: Uuid, expected: u16) -> Value {
        let response = self
            .project_request(reqwest::Method::POST, project, "working-directory")
            .header("X-Prism3D-Profile", profile.to_string())
            .json(&json!({}))
            .send()
            .await
            .unwrap();
        response_json(response, expected).await
    }

    async fn get(&self, path: &str, profile: Option<Uuid>) -> Response {
        let request = self.client.get(format!("{}{path}", self.endpoint));
        let request = match profile {
            Some(id) => request.header("X-Prism3D-Profile", id.to_string()),
            None => request,
        };
        request.send().await.unwrap()
    }

    async fn import(&self, profile: Uuid, form: Form) -> Response {
        self.client
            .post(&self.endpoint)
            .header("X-Prism3D-Profile", profile.to_string())
            .header("X-Prism3D-Upload", "1")
            .multipart(form)
            .send()
            .await
            .unwrap()
    }
}

impl Drop for Api {
    fn drop(&mut self) {
        self.server.abort();
    }
}

fn fixture() -> Vec<u8> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    for &(path, bytes) in PARTS {
        zip.start_file(path, SimpleFileOptions::default()).unwrap();
        zip.write_all(bytes.as_bytes()).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

fn form(import_id: Uuid, title: &str, url: &str, file: Vec<u8>) -> Form {
    Form::new()
        .text("import_id", import_id.to_string())
        .text("title", title.to_owned())
        .text("source_url", url.to_owned())
        .part("file", Part::bytes(file).file_name(FILE_NAME))
}

/// The project route uses the Library record's ID, not its importing revision.
fn project_id(project: &Value) -> Uuid {
    serde::Deserialize::deserialize(&project["id"]).expect("expected a Library project ID")
}

async fn response_json(response: Response, status: u16) -> Value {
    let actual = response.status();
    assert_eq!(response.headers()["cache-control"], "private, no-store");
    let text = response.text().await.unwrap();
    assert_eq!(actual, status, "{text}");
    let value: Value = serde_json::from_str(&text).unwrap();
    if status >= 400 {
        assert!(value["error"].is_string(), "{value}");
    }
    value
}

#[tokio::test]
async fn an_import_is_private_and_rebuilds_verified_parts_from_rustfs() {
    let storage = Rustfs::start().await;
    let api = Api::start(storage.config()).await;
    let profile = Uuid::new_v4();
    let stranger = Uuid::new_v4();
    let import_id = Uuid::new_v4();
    let request = form(import_id, "  Desk bracket  ", SOURCE, fixture())
        .text("creator", "  Maker & Co.  ")
        .text("license", "Custom license – see listing");
    let project = response_json(api.import(profile, request).await, 201).await;
    let id = project["id"].as_str().unwrap();
    let revision = project["revision_id"].as_str().unwrap();
    assert!(Uuid::parse_str(id).is_ok());
    assert!(Uuid::parse_str(revision).is_ok());
    assert_eq!(
        project,
        json!({
            "id": id, "revision_id": revision, "title": "Desk bracket", "source_url": SOURCE,
            "location_id": project["location_id"], "location_name":"Workshop Library","can_move":true,
            "location_revision": project["location_revision"],
            "creator": "  Maker & Co.  ", "license": "Custom license – see listing",
            "file_name": FILE_NAME, "file_count": 1,
            "original": originals::metadata(&fixture()),
            "details": {
                "description": null, "profile_title": null, "plate_count": null,
                "file_size": fixture().len(), "has_cover": false,
            },
        }),
    );
    let detail = format!("/{id}");
    let download = format!("{detail}/revisions/{revision}/download");
    let mine = response_json(api.get("", Some(profile)).await, 200).await;
    assert_eq!(
        mine,
        json!({ "storage_configured": true, "projects": [&project] })
    );
    assert_eq!(
        response_json(api.get(&detail, Some(profile)).await, 200).await,
        project
    );
    let others = response_json(api.get("", Some(stranger)).await, 200).await;
    assert_eq!(others["projects"], json!([]));
    for path in [&detail, &download] {
        response_json(api.get(path, None).await, 401).await;
        response_json(api.get(path, Some(stranger)).await, 404).await;
        assert_hidden_from_admin(&api, stranger, &format!("/api/projects/library{path}")).await;
    }
    let wrong_revision = format!("{detail}/revisions/{}/download", Uuid::new_v4());
    response_json(api.get(&wrong_revision, Some(profile)).await, 404).await;

    assert_roundtrip(api.get(&download, Some(profile)).await).await;
    let part_key = assert_blob_storage(&storage).await;
    let retry = form(import_id, "Changed title must not win", SOURCE, fixture());
    assert_eq!(
        response_json(api.import(profile, retry).await, 200).await,
        project
    );
    let second = form(
        import_id,
        "Another profile can reuse the ID",
        SOURCE,
        fixture(),
    );
    let second = response_json(api.import(stranger, second).await, 201).await;
    assert_ne!(second["id"], project["id"]);
    assert!(second["creator"].is_null());
    assert!(second["license"].is_null());
    assert_eq!(
        response_json(api.get("", Some(profile)).await, 200).await,
        mine
    );
    assert_blob_not_overwritten(&storage, &part_key).await;

    overwrite_blob(
        &storage,
        &part_key,
        ByteStream::from_static(b"damaged gzip"),
    )
    .await;
    response_json(api.get(&download, Some(profile)).await, 503).await;
    originals::assert_bytes(&api, profile, &project, &fixture()).await;
}

async fn assert_hidden_from_admin(api: &Api, profile: Uuid, path: &str) {
    use tower::ServiceExt;
    let request = axum::http::Request::get(path)
        .header("X-Prism3D-Profile", profile.to_string())
        .header("X-Prism3D-Role", "admin")
        .body(axum::body::Body::empty())
        .unwrap();
    let response = api.router.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), 404);
}

/// The file name a download offers, decoded from its `Content-Disposition`.
fn attachment_name(response: &Response) -> String {
    let header = response.headers()["content-disposition"].to_str().unwrap();
    let (kind, fields) = header.split_once("; ").unwrap();
    assert_eq!(kind, "attachment");
    let fields: BTreeMap<_, _> = fields
        .split("; ")
        .map(|field| field.split_once('=').unwrap())
        .collect();
    let (charset, encoded) = fields["filename*"].split_once("''").unwrap();
    assert_eq!(charset, "UTF-8");
    percent_encoding::percent_decode_str(encoded)
        .decode_utf8()
        .unwrap()
        .into_owned()
}

/// A stored path's top folder and its file extension.
fn folder_and_extension(path: &str) -> (&str, &str) {
    let (folder, rest) = path.split_once('/').unwrap();
    let (_, extension) = rest.rsplit_once('.').unwrap();
    (folder, extension)
}

/// Whether a request path or object key addresses an immutable part.
fn addresses_part(path: &str) -> bool {
    let segments: Vec<_> = path.split('/').collect();
    segments.windows(2).any(|pair| pair == ["parts", "sha256"])
}

/// Whether a reported time is the instant stored for a row.
async fn is_stored_time(
    pool: &Pool,
    stored: [&'static str; 2],
    id: Uuid,
    reported: &Value,
) -> bool {
    let [postgres, sqlite] = stored;
    let reported = reported.as_str().unwrap();
    let instant = chrono::DateTime::parse_from_rfc3339(reported).unwrap();
    assert_eq!(instant.offset().local_minus_utc(), 0);
    let (query, value) = match pool.engine() {
        project_service::Engine::Postgres => (postgres, reported.to_owned()),
        project_service::Engine::Sqlite => (
            sqlite,
            instant
                .to_utc()
                .to_rfc3339_opts(chrono::SecondsFormat::Micros, true),
        ),
    };
    owner_sql!(
        pool,
        sqlx::query_scalar(query).bind(id).bind(value),
        fetch_one
    )
    .unwrap()
}

/// Install a fixture failure only at the final row insert, not during setup.
async fn refuse_import(pool: &Pool, refuse: bool) {
    let query = match (pool.engine(), refuse) {
        (project_service::Engine::Postgres, true) => {
            "alter table project_file_revisions add constraint reject_import check (false)"
        }
        (project_service::Engine::Postgres, false) => {
            "alter table project_file_revisions drop constraint reject_import"
        }
        (project_service::Engine::Sqlite, true) => {
            "create trigger reject_import before insert on project_file_revisions
             begin select raise(abort, 'fixture rejects revision insert'); end"
        }
        (project_service::Engine::Sqlite, false) => "drop trigger reject_import",
    };
    owner_sql!(pool, sqlx::query(query), execute).unwrap();
}

async fn assert_roundtrip(response: Response) {
    assert_eq!(response.status(), 200);
    assert_eq!(response.headers()["content-type"], "model/3mf");
    assert_eq!(response.headers()["cache-control"], "private, no-store");
    assert_eq!(attachment_name(&response), "café print.3mf");
    let mut zip = ZipArchive::new(Cursor::new(response.bytes().await.unwrap())).unwrap();
    let mut parts = BTreeMap::new();
    for index in 0..zip.len() {
        let mut part = zip.by_index(index).unwrap();
        let mut contents = String::new();
        part.read_to_string(&mut contents).unwrap();
        parts.insert(part.name().unwrap().into_owned(), contents);
    }
    assert_eq!(
        parts,
        PARTS
            .iter()
            .map(|&(path, value)| (path.to_owned(), value.to_owned()))
            .collect()
    );
}

fn blob_key(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    format!("parts/sha256/{}", hex::encode(Sha256::digest(bytes)))
}

async fn overwrite_blob(storage: &Rustfs, key: &str, body: ByteStream) {
    storage
        .s3
        .put_object()
        .bucket(&storage.bucket)
        .key(key)
        .body(body)
        .send()
        .await
        .unwrap();
}

async fn assert_blob_storage(storage: &Rustfs) -> String {
    let listing = storage
        .s3
        .list_objects_v2()
        .bucket(&storage.bucket)
        .prefix("parts/sha256/")
        .send()
        .await
        .unwrap();
    let keys: Vec<_> = listing
        .contents()
        .iter()
        .map(|object| object.key().unwrap())
        .collect();
    let original = blob_key(&fixture());
    assert!(keys.contains(&original.as_str()));
    assert_eq!(
        keys.len(),
        PARTS.len(),
        "four unique parts plus the original"
    );
    for &(_, part) in PARTS {
        let key = blob_key(part.as_bytes());
        assert!(keys.contains(&key.as_str()), "missing {key}");
    }
    let key = blob_key(b"<model/>");
    let gzip = storage
        .s3
        .get_object()
        .bucket(&storage.bucket)
        .key(&key)
        .send()
        .await
        .unwrap()
        .body
        .collect()
        .await
        .unwrap()
        .into_bytes();
    let mut part = String::new();
    flate2::read::GzDecoder::new(gzip.as_ref())
        .read_to_string(&mut part)
        .unwrap();
    assert!(PARTS.iter().any(|&(_, payload)| payload == part));
    storage
        .s3
        .put_object()
        .bucket(&storage.bucket)
        .key(&key)
        .body(ByteStream::from(gzip))
        .metadata("existing", "keep")
        .send()
        .await
        .unwrap();
    key
}

async fn assert_blob_not_overwritten(storage: &Rustfs, key: &str) {
    let head = storage
        .s3
        .head_object()
        .bucket(&storage.bucket)
        .key(key)
        .send()
        .await
        .unwrap();
    assert_eq!(head.metadata().unwrap()["existing"], "keep");
}

#[tokio::test]
async fn the_listing_url_is_preserved_without_making_an_http_request() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    let listing = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!(
        "http://{}/listing?model=12#files",
        listing.local_addr().unwrap()
    );
    let contacted = Arc::new(AtomicBool::new(false));
    let seen = contacted.clone();
    let server = tokio::spawn(async move {
        axum::serve(
            listing,
            axum::Router::new().fallback(move || async move {
                seen.store(true, Ordering::Relaxed);
                "The listing should never be read"
            }),
        )
        .await
    });

    let storage = Rustfs::start().await;
    let api = Api::start(storage.config()).await;
    let request = form(Uuid::new_v4(), "Desk bracket", &url, fixture());
    let response = api.import(Uuid::new_v4(), request).await;
    assert!(!contacted.load(Ordering::Relaxed));
    assert_eq!(response_json(response, 201).await["source_url"], url);
    server.abort();
}

#[tokio::test]
async fn failed_imports_leave_no_library_records_and_can_retry_the_attempt() {
    let storage = Rustfs::start().await;
    let api = Api::start(storage.missing_bucket_config()).await;
    let profile = Uuid::new_v4();
    let import_id = Uuid::new_v4();
    for url in [
        "file:///local.3mf",
        "https://user:secret@models.example/a",
        "https://@models.example/a",
        "https:///models.example",
    ] {
        let response = api
            .import(profile, form(import_id, "Desk bracket", url, fixture()))
            .await;
        response_json(response, 422).await;
    }
    let invalid_zip = form(import_id, "Desk bracket", SOURCE, b"invalid ZIP".to_vec());
    response_json(api.import(profile, invalid_zip).await, 422).await;
    let response = api
        .import(profile, form(import_id, "Desk bracket", SOURCE, fixture()))
        .await;
    let error = response_json(response, 503).await.to_string();
    assert!(!error.contains(&storage.server.access));
    assert!(!error.contains(&storage.server.secret));
    assert_eq!(
        response_json(api.get("", Some(profile)).await, 200).await["projects"],
        json!([])
    );

    let api = Api::start(storage.config()).await;
    refuse_import(api.pool(), true).await;
    let request = || form(import_id, "Desk bracket", SOURCE, fixture());
    response_json(api.import(profile, request()).await, 500).await;
    let project_count: i64 = owner_sql!(
        api.pool(),
        sqlx::query_scalar("select count(*) from projects"),
        fetch_one
    )
    .unwrap();
    assert_eq!(
        project_count, 0,
        "late SQL failure must roll back the project row"
    );
    refuse_import(api.pool(), false).await;
    let (a, b) = tokio::join!(
        api.import(profile, request()),
        api.import(profile, request())
    );
    let (created, replayed) = if a.status() == 201 { (a, b) } else { (b, a) };
    assert_eq!(
        response_json(created, 201).await,
        response_json(replayed, 200).await
    );
}
