#[path = "managed_s3/administration.rs"]
mod administration;
#[path = "managed_s3/tiering.rs"]
mod tiering;

use prism3d_contracts::storage::objects_v1::StorageError;
use prism3d_storage::registry::{
    BucketCustody, LocalRegistry, ProtectedBucket, S3Deployment, S3Transport,
};

use super::*;
use axum::http::Method;

const REGION: &str = "us-east-1";
const BUCKET_BUDGET: u64 = 4 * 1024 * 1024 * 1024;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(120);
// The move response and the reconstructed archive cover only the small test project.
const PROJECT_RESPONSE_LIMIT_BYTES: usize = 1024 * 1024;

struct DisposableCustody;

impl BucketCustody for DisposableCustody {
    fn check(&self) -> Result<(), StorageError> {
        // The fixture exclusively owns the uniquely named bucket.
        Ok(())
    }
}

pub(super) struct Fixture {
    pub api: Api,
    pub location: Uuid,
    pub writer: Uuid,
    pub(super) local: Uuid,
    pub storage: Rustfs,
    registry: Arc<LocalRegistry>,
    root: tempfile::TempDir,
    _db: test_support::Postgres,
}

impl Fixture {
    pub(super) async fn start() -> Self {
        let storage = Rustfs::start().await;
        let root = tempfile::tempdir().unwrap();
        let db = test_support::postgres().await;
        let registry = Arc::new(Self::registry(&storage, &root, &db).await);
        let installation = registry.installation().await.unwrap();
        let local = installation.initial;
        registry
            .initialize_fresh_local(local, "Library", "Local Library")
            .await
            .unwrap();
        let managed = project_service::ManagedStorage::from_registry(
            installation.lineage,
            registry.clone(),
            local,
        );
        let mut api = Api::start(Config::default().with_managed_storage(managed)).await;
        // Large full-bucket verification competes with the other disposable
        // Library fixtures in the instrumented test suite.
        api.client = Client::builder().timeout(REQUEST_TIMEOUT).build().unwrap();
        let writer = Uuid::new_v4();
        let settings = settings::read(&api, writer).await;
        assert_eq!(settings["can_add_s3"], true);
        settings::save(
            &api,
            Some(writer),
            enrollment(&storage, &settings, "https://not-enrolled.invalid"),
            409,
        )
        .await;
        let enrolled = settings::save(
            &api,
            Some(writer),
            enrollment(&storage, &settings, &storage.server.endpoint),
            200,
        )
        .await;
        let location = enrolled["locations"]
            .as_array()
            .unwrap()
            .iter()
            .find(|location| location["name"] == "Remote Library")
            .unwrap();
        assert_eq!(location["kind"], "external");
        assert_eq!(location["available"], true);
        assert_eq!(location["is_default"], false);
        assert_eq!(
            location["external"],
            json!({
                "bucket":storage.bucket, "region":REGION, "endpoint":storage.server.endpoint
            })
        );
        Self {
            api,
            location: revisions::uuid(&location["id"]),
            writer,
            local: local.into(),
            storage,
            registry,
            root,
            _db: db,
        }
    }

    async fn registry(
        storage: &Rustfs,
        root: &tempfile::TempDir,
        db: &test_support::Postgres,
    ) -> LocalRegistry {
        let location = ProtectedBucket::new(
            &storage.server.endpoint,
            REGION,
            &storage.bucket,
            BUCKET_BUDGET,
            Arc::new(DisposableCustody),
            S3Transport::TrustedPrivateHttp,
        )
        .unwrap();
        let deployment = S3Deployment::new([7; 32], [("remote".into(), location)].into());
        LocalRegistry::postgres(
            db.pool.clone(),
            [("Library".into(), root.path().canonicalize().unwrap())].into(),
        )
        .await
        .unwrap()
        .with_s3(deployment)
    }

    async fn project_request(
        &self,
        method: Method,
        project: &Value,
        resource: &str,
        json_body: Option<Value>,
    ) -> Response {
        let id = project_id(project);
        let mut request = Request::builder()
            .method(method)
            .uri(format!("{LIBRARY_PATH}/{id}/{resource}"))
            .header("X-Prism3D-Profile", self.writer.to_string());
        let body = if let Some(json_body) = json_body {
            request = request.header("Content-Type", "application/json");
            Body::from(json_body.to_string())
        } else {
            Body::empty()
        };
        tokio::time::timeout(
            REQUEST_TIMEOUT,
            self.api
                .request_in_process(request.body(body).unwrap(), PROJECT_RESPONSE_LIMIT_BYTES),
        )
        .await
        .expect("managed Library route timed out")
    }
}

fn enrollment(storage: &Rustfs, settings: &Value, endpoint: &str) -> Value {
    json!({
        "action":"add_s3", "revision":settings["revision"], "name":"Remote Library",
        "endpoint": endpoint, "bucket":storage.bucket, "region":REGION,
        "access_key_id":storage.server.access, "secret_access_key":storage.server.secret
    })
}

#[tokio::test]
async fn fresh_enrolled_rustfs_keeps_exact_originals_larger_than_the_old_storage_limit() {
    let f = Fixture::start().await;
    let mut bytes = vec![0xa4; 64 * 1024 * 1024 + 1];
    *bytes.last_mut().unwrap() = 0x7e;
    let form = local::upload(Uuid::new_v4(), f.location, "original.step", &bytes);
    let saved = response_json(local::send(&f.api, f.writer, form).await, 201).await;
    assert_eq!(saved["location_id"], f.location.to_string());
    let result = originals::download(&f.api, f.writer, &saved).await;
    assert_eq!(result.status(), 200);
    assert_eq!(result.bytes().await.unwrap().as_ref(), bytes);
    let entries = f
        .storage
        .s3
        .list_objects_v2()
        .bucket(&f.storage.bucket)
        .send()
        .await
        .unwrap();
    assert!(
        entries
            .contents()
            .iter()
            .any(|entry| entry.size() == Some(bytes.len() as i64))
    );
}

#[tokio::test]
async fn a_complete_project_moves_between_fresh_local_and_rustfs_without_changing_revisions() {
    let f = Fixture::start().await;
    let bytes = fixture();
    let form = local::upload(Uuid::new_v4(), f.local, FILE_NAME, &bytes)
        .text("source_url", SOURCE)
        .text("creator", "Fixture author");
    let initial = response_json(local::send(&f.api, f.writer, form).await, 201).await;
    let remote = move_project(&f, &initial, f.location).await;
    originals::assert_bytes(&f.api, f.writer, &remote, &bytes).await;
    let local = move_project(&f, &remote, f.local).await;
    originals::assert_bytes(&f.api, f.writer, &local, &bytes).await;
    let rebuilt = f
        .project_request(
            Method::GET,
            &local,
            &format!(
                "revisions/{}/download",
                local["revision_id"].as_str().unwrap()
            ),
            None,
        )
        .await;
    assert_parts(rebuilt, PARTS).await;
}

async fn assert_parts(rebuilt: Response, parts: &[(&str, &str)]) {
    assert_eq!(rebuilt.status(), 200);
    let mut zip = ZipArchive::new(Cursor::new(rebuilt.bytes().await.unwrap())).unwrap();
    assert_eq!(zip.len(), parts.len());
    for (path, expected) in parts {
        let mut contents = String::new();
        zip.by_name(path)
            .unwrap()
            .read_to_string(&mut contents)
            .unwrap();
        assert_eq!(&contents, expected);
    }
}

async fn move_project(f: &Fixture, from: &Value, target: Uuid) -> Value {
    let response = f
        .project_request(
            Method::POST,
            from,
            "move",
            Some(json!({
                "source_id":from["location_id"], "location_revision":from["location_revision"],
                "location_id":target,
            })),
        )
        .await;
    let moved = response_json(response, 200).await;
    assert_eq!(moved["location_id"], target.to_string());
    for field in ["id", "revision_id", "original", "source_url", "creator"] {
        assert_eq!(moved[field], from[field]);
    }
    moved
}
