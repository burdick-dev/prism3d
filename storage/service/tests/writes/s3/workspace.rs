use std::io::Write;

use prism3d_storage::registry::{LocalRegistry, RemoteWorkspace};

use super::super::common::Fixture;
use super::*;

const DIRECTORY: &str = "Projects/Example";
const MANIFEST: &str = "Projects/Example/project.json";
const NESTED_FILE: &str = "Projects/Example/Support/project.json";
const FOUR_MIB: usize = 4 * 1024 * 1024;

async fn open(fixture: &Fixture, bucket: &BucketFixture, maximum: u64) -> RemoteWorkspace {
    let registry: Arc<LocalRegistry> = Arc::new(
        fixture
            .connect()
            .await
            .with_s3(bucket.deployment_with_budget(DEPLOYMENT_KEY, &bucket.name, maximum)),
    );
    let (issuer, audience) = bind_caller_audience();
    let caller = issuer.issue(ProfileId::from(Uuid::new_v4()));
    let location = registry
        .admin(&Host(audience))
        .enroll_bucket(&caller, DEPLOYMENT_SLOT, "Workspace", bucket.credentials())
        .await
        .unwrap();
    let Workspace::Remote(workspace) = registry.projects_workspace().at(location.id).await.unwrap()
    else {
        panic!("enrolled bucket returned a local workspace");
    };
    workspace
}

fn receipt(size: usize) -> Vec<u8> {
    let mut bytes = b"{}".to_vec();
    bytes.resize(size, b' ');
    bytes
}

#[tokio::test]
async fn a_manifest_at_its_own_limit_can_be_published_and_copied_in_a_small_slot() {
    on_both_engines(async |fixture| {
        let bucket = BucketFixture::fresh().await;
        let workspace = open(&fixture, &bucket, TEST_BUDGET).await;
        let expected = receipt(FOUR_MIB);
        assert_eq!(
            workspace
                .put_manifest(MANIFEST, expected.clone(), None)
                .await,
            Ok(true)
        );
        let current = workspace.read_manifest(MANIFEST).await.unwrap().unwrap();
        assert_eq!(current.bytes(), expected);
        let listing = workspace.list(DIRECTORY).await.unwrap();
        let [entry] = listing.as_slice() else {
            panic!("the workspace contains only its manifest");
        };
        assert_eq!(entry.key(), MANIFEST);
        let mut bytes = Vec::new();
        workspace
            .copy_listed(DIRECTORY, entry, &mut bytes)
            .await
            .unwrap();
        assert_eq!(bytes, expected);
    })
    .await;
}

#[tokio::test]
async fn a_large_slot_does_not_allow_an_oversized_manifest_through_any_workspace_path() {
    on_both_engines(async |fixture| {
        let bucket = BucketFixture::fresh().await;
        let workspace = open(&fixture, &bucket, 8 * 1024 * 1024).await;
        let oversized = receipt(FOUR_MIB + 1);
        assert_eq!(
            workspace
                .put_manifest(MANIFEST, oversized.clone(), None)
                .await,
            Err(StorageError::Capacity)
        );
        assert!(workspace.list(DIRECTORY).await.unwrap().is_empty());

        // An object written outside the workspace port still cannot bypass its read limit.
        bucket
            .control
            .put_object()
            .bucket(&bucket.name)
            .key(MANIFEST)
            .body(oversized.into())
            .send()
            .await
            .unwrap();
        assert_eq!(
            workspace.read_manifest(MANIFEST).await.err(),
            Some(StorageError::Unverified)
        );
        let listing = workspace.list(DIRECTORY).await.unwrap();
        let [entry] = listing.as_slice() else {
            panic!("the workspace contains only the oversized manifest");
        };
        let mut bytes = Vec::new();
        assert_eq!(
            workspace.copy_listed(DIRECTORY, entry, &mut bytes).await,
            Err(StorageError::Unverified)
        );
        assert!(bytes.is_empty());
    })
    .await;
}

#[tokio::test]
async fn a_nested_project_json_is_a_working_file_and_still_uses_the_slot_budget() {
    on_both_engines(async |fixture| {
        let bucket = BucketFixture::fresh().await;
        let workspace = open(&fixture, &bucket, 2).await;
        let mut working = tempfile::tempfile().unwrap();
        working.write_all(b"abc").unwrap();
        assert_eq!(
            workspace.put_file(NESTED_FILE, working, 3).await,
            Err(StorageError::Capacity)
        );
        assert!(workspace.list(DIRECTORY).await.unwrap().is_empty());

        bucket.mutate(NESTED_FILE, b"abc").await;
        let mut bytes = Vec::new();
        assert_eq!(
            workspace.copy_file(NESTED_FILE, 3, &mut bytes).await,
            Err(StorageError::Capacity)
        );
        let listing = workspace.list(DIRECTORY).await.unwrap();
        let [entry] = listing.as_slice() else {
            panic!("the workspace contains one working file");
        };
        assert_eq!(
            workspace.copy_listed(DIRECTORY, entry, &mut bytes).await,
            Err(StorageError::Capacity)
        );
        assert!(bytes.is_empty());
    })
    .await;
}

#[tokio::test]
async fn a_listed_nonportable_name_is_not_a_copyable_working_file() {
    on_both_engines(async |fixture| {
        let bucket = BucketFixture::fresh().await;
        let workspace = open(&fixture, &bucket, TEST_BUDGET).await;
        let key = "Projects/Example/wire#frame.step";
        bucket.mutate(key, b"abc").await;
        let listing = workspace.list(DIRECTORY).await.unwrap();
        let [entry] = listing.as_slice() else {
            panic!("the broader inventory includes the nonportable key");
        };
        assert_eq!(entry.key(), key);
        let mut bytes = Vec::new();
        assert_eq!(
            workspace.copy_listed(DIRECTORY, entry, &mut bytes).await,
            Err(StorageError::Conflict)
        );
        assert!(bytes.is_empty());
    })
    .await;
}
