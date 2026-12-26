#[path = "s3/processes.rs"]
mod processes;
#[path = "s3/settings.rs"]
mod settings;
#[path = "s3/size.rs"]
mod size;
#[path = "s3/workspace.rs"]
mod workspace;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use aws_sdk_s3::Client;
use aws_sdk_s3::config::{
    BehaviorVersion, Credentials, Region, RequestChecksumCalculation, ResponseChecksumValidation,
};
use aws_smithy_http_client::tls::{Provider, rustls_provider::CryptoMode};
use prism3d_contracts::host::identity_v1::{
    Action, Admission, AdmissionTarget, Caller, CallerAudience, Identity, IdentityError, ProfileId,
    bind_caller_audience,
};
use prism3d_contracts::storage::objects_v1::{
    ByteRange, ManagedObjects, ReleaseRequest, StorageError, WriteStatus, bind_owner,
};
use prism3d_storage::registry::{
    AdminError, BucketCredentials, BucketCustody, ProtectedBucket, S3Deployment, S3Transport,
    Workspace,
};
use test_support::RustfsServer;
use uuid::Uuid;

use super::{BYTES, Pause, Paused, Slice, on_both_engines, request};

const DEPLOYMENT_SLOT: &str = "s3-dedicated";
const DEPLOYMENT_KEY: [u8; 32] = [41; 32];
const TEST_BUDGET: u64 = 8192;
const REGION: &str = "us-east-1";

pub(super) struct Host(pub(super) CallerAudience);

impl Identity for Host {
    fn admit<'a>(
        &'a self,
        _: &'a Caller,
        _: AdmissionTarget,
    ) -> std::pin::Pin<Box<dyn Future<Output = Result<Admission, IdentityError>> + Send + 'a>> {
        Box::pin(async { Err(IdentityError::Forbidden) })
    }

    fn authorize<'a>(
        &'a self,
        caller: &'a Caller,
        action: Action,
    ) -> std::pin::Pin<Box<dyn Future<Output = Result<Admission, IdentityError>> + Send + 'a>> {
        Box::pin(async move {
            assert_eq!(action, Action::Administer);
            Ok(Admission::Profile(*self.0.evidence(caller)?))
        })
    }
}

#[derive(Default)]
struct Custody(AtomicBool);

impl BucketCustody for Custody {
    fn check(&self) -> Result<(), StorageError> {
        if self.0.load(Ordering::Acquire) {
            return Err(StorageError::Uncertain);
        }
        Ok(())
    }
}

struct BucketFixture {
    server: Arc<RustfsServer>,
    name: String,
    control: Client,
    custody: Arc<Custody>,
}

impl BucketFixture {
    async fn fresh() -> Self {
        let server = RustfsServer::shared().await;
        let name = format!("owner-{}", Uuid::new_v4().simple());
        let http = aws_smithy_http_client::Builder::new()
            .tls_provider(Provider::Rustls(CryptoMode::AwsLc))
            .build_https();
        let control = Client::from_conf(
            aws_sdk_s3::Config::builder()
                .behavior_version(BehaviorVersion::latest())
                .http_client(http)
                .endpoint_url(&server.endpoint)
                .region(Region::new(REGION))
                .force_path_style(true)
                .credentials_provider(Credentials::new(
                    &server.access,
                    &server.secret,
                    None,
                    None,
                    "fixture",
                ))
                .request_checksum_calculation(RequestChecksumCalculation::WhenRequired)
                .response_checksum_validation(ResponseChecksumValidation::WhenRequired)
                .build(),
        );
        // Only the test deployment provisions or mutates the bucket.
        control.create_bucket().bucket(&name).send().await.unwrap();
        Self {
            server,
            name,
            control,
            custody: Arc::new(Custody::default()),
        }
    }

    fn deployment(&self, key: [u8; 32], bucket: &str) -> S3Deployment {
        self.deployment_with_budget(key, bucket, TEST_BUDGET)
    }

    fn deployment_with_budget(&self, key: [u8; 32], bucket: &str, maximum: u64) -> S3Deployment {
        let protected = ProtectedBucket::new(
            &self.server.endpoint,
            REGION,
            bucket,
            maximum,
            self.custody.clone(),
            S3Transport::TrustedPrivateHttp,
        )
        .unwrap();
        S3Deployment::new(key, [(DEPLOYMENT_SLOT.into(), protected)].into())
    }

    fn credentials(&self) -> BucketCredentials {
        BucketCredentials::new(self.server.access.clone(), self.server.secret.clone()).unwrap()
    }

    async fn mutate(&self, key: &str, content: &'static [u8]) {
        self.control
            .put_object()
            .bucket(&self.name)
            .key(key)
            .body(aws_sdk_s3::primitives::ByteStream::from_static(content))
            .send()
            .await
            .unwrap();
    }

    async fn object_key(&self) -> String {
        let list = self
            .control
            .list_objects_v2()
            .bucket(&self.name)
            .prefix("objects/")
            .send()
            .await
            .unwrap();
        let [only] = list.contents() else {
            panic!("exactly one immutable candidate was expected")
        };
        only.key().unwrap().to_owned()
    }

    async fn deny_candidate_uploads(&self) {
        self.deny_uploads("objects/*").await;
    }

    async fn deny_uploads(&self, key: &str) {
        let policy = serde_json::json!({
            "Version": "2012-10-17",
            "Statement": [{
                "Effect": "Deny",
                "Principal": "*",
                "Action": "s3:PutObject",
                "Resource": format!("arn:aws:s3:::{}/{key}", self.name),
            }]
        });
        self.control
            .put_bucket_policy()
            .bucket(&self.name)
            .policy(policy.to_string())
            .send()
            .await
            .unwrap();
    }
}

#[tokio::test]
async fn a_remote_workspace_requires_deployment_custody_before_scanning() {
    on_both_engines(async |fixture| {
        let s3 = BucketFixture::fresh().await;
        let registry = Arc::new(
            fixture
                .connect()
                .await
                .with_s3(s3.deployment(DEPLOYMENT_KEY, &s3.name)),
        );
        let (issuer, audience) = bind_caller_audience();
        let host = Host(audience);
        let caller = issuer.issue(ProfileId::from(Uuid::new_v4()));
        let location = registry
            .admin(&host)
            .enroll_bucket(&caller, DEPLOYMENT_SLOT, "Native", s3.credentials())
            .await
            .unwrap();

        let unconfigured = Arc::new(fixture.connect().await);
        assert_eq!(
            unconfigured
                .projects_workspace()
                .at(location.id)
                .await
                .err(),
            Some(StorageError::Unavailable)
        );
        let workspaces = registry.projects_workspace();
        s3.custody.0.store(true, Ordering::Release);
        assert_eq!(
            workspaces.at(location.id).await.err(),
            Some(StorageError::Uncertain)
        );

        s3.custody.0.store(false, Ordering::Release);
        let Workspace::Remote(workspace) = workspaces.at(location.id).await.unwrap() else {
            panic!("the saved location is a bucket");
        };
        let directory = "Projects/Part [abcd1234abcd]";
        let key = format!("{directory}/part.step");
        s3.mutate(&key, b"native").await;
        let listing = workspace.list(directory).await.unwrap();
        let [entry] = listing.as_slice() else {
            panic!("the workspace contains one native file");
        };
        assert_eq!(entry.key(), key);
        assert_eq!(entry.size(), 6);
    })
    .await;
}

#[tokio::test]
async fn owner_lifecycle_uses_one_enrolled_bucket_and_verified_private_reads() {
    on_both_engines(async |fixture| {
        let s3 = BucketFixture::fresh().await;
        let registry = fixture
            .connect()
            .await
            .with_s3(s3.deployment(DEPLOYMENT_KEY, &s3.name));
        let (issuer, audience) = bind_caller_audience();
        let host = Host(audience);
        let admin = registry.admin(&host);
        let caller = issuer.issue(prism3d_contracts::host::identity_v1::ProfileId::from(
            Uuid::new_v4(),
        ));
        let (foreign, _) = bind_caller_audience();
        let outsider = foreign.issue(prism3d_contracts::host::identity_v1::ProfileId::from(
            Uuid::new_v4(),
        ));
        assert_eq!(
            admin
                .enroll_bucket(&outsider, "unknown", "", s3.credentials())
                .await,
            Err(AdminError::Forbidden)
        );
        let location = admin
            .enroll_bucket(&caller, DEPLOYMENT_SLOT, "Dedicated", s3.credentials())
            .await
            .unwrap();
        admin.probe_bucket(&caller, location.id).await.unwrap();
        let owner = Uuid::new_v4().into();
        let (grant, access) = bind_owner(owner);
        let (denied, _) = bind_owner(owner);
        let objects: &dyn ManagedObjects = &registry.objects(access);
        let exact = request(location.id, BYTES);
        objects.reserve(&grant, exact).await.unwrap();
        objects
            .stage(&grant, exact.id, &mut Slice(BYTES))
            .await
            .unwrap();
        objects.verify(&grant, exact.id).await.unwrap();
        let reference = objects.publish(&grant, exact.id).await.unwrap();
        let range = ByteRange {
            offset: 4,
            length: 5,
        };
        assert_eq!(
            objects.open_range(&denied, reference, range).await.err(),
            Some(StorageError::Forbidden)
        );
        let mut reader = objects.open_range(&grant, reference, range).await.unwrap();
        // A same-size change beyond the range must not be hidden by serving a
        // fresh prefix. A reader already backed by private bytes still works.
        s3.mutate(&s3.object_key().await, b"one exact private byte versioN")
            .await;
        assert_eq!(
            objects.open_range(&grant, reference, range).await.err(),
            Some(StorageError::Unverified)
        );
        let release = ReleaseRequest {
            id: Uuid::new_v4().into(),
            reference,
        };
        objects.release(&grant, release).await.unwrap();
        assert_eq!(
            objects.open_range(&grant, reference, range).await.err(),
            Some(StorageError::Missing)
        );
        let mut delivered = [0; 5];
        assert_eq!(reader.read(&mut delivered).await.unwrap(), 5);
        assert_eq!(&delivered, &BYTES[4..9]);
        assert_eq!(reader.read(&mut delivered).await.unwrap(), 0);
        assert_eq!(objects.publish(&grant, exact.id).await.unwrap(), reference);
        assert_eq!(
            objects.write_status(&grant, exact.id).await.unwrap(),
            WriteStatus::Published(reference)
        );
    })
    .await;
}

#[tokio::test]
async fn rotation_requires_the_same_marker_and_saved_credentials_need_the_external_key() {
    on_both_engines(async |fixture| {
        let s3 = BucketFixture::fresh().await;
        let registry = fixture
            .connect()
            .await
            .with_s3(s3.deployment(DEPLOYMENT_KEY, &s3.name));
        let (issuer, audience) = bind_caller_audience();
        let host = Host(audience);
        let caller = issuer.issue(prism3d_contracts::host::identity_v1::ProfileId::from(
            Uuid::new_v4(),
        ));
        let admin = registry.admin(&host);
        let first = admin
            .enroll_bucket(&caller, DEPLOYMENT_SLOT, "Original", s3.credentials())
            .await
            .unwrap();
        let renamed = admin
            .rename_location(&caller, first.id, first.revision, "Renamed")
            .await
            .unwrap();
        let rotated = admin
            .rotate_bucket(&caller, renamed.id, renamed.revision, s3.credentials())
            .await
            .unwrap();
        assert_eq!(rotated.name, "Renamed");
        assert_eq!(rotated.id, first.id);
        assert_ne!(rotated.revision, renamed.revision);
        let invalid_credentials =
            BucketCredentials::new("another-access-key".into(), "not-the-secret".into()).unwrap();
        assert_eq!(
            admin
                .rotate_bucket(&caller, rotated.id, rotated.revision, invalid_credentials)
                .await,
            Err(StorageError::Unavailable.into())
        );
        admin.probe_bucket(&caller, rotated.id).await.unwrap();
        assert_eq!(registry.location(rotated.id).await.unwrap(), rotated);
        assert_eq!(
            admin
                .rotate_bucket(&caller, first.id, first.revision, s3.credentials())
                .await,
            Err(AdminError::Conflict)
        );

        let no_key = fixture
            .connect()
            .await
            .with_s3(s3.deployment([17; 32], &s3.name));
        assert_eq!(
            no_key.admin(&host).probe_bucket(&caller, first.id).await,
            Err(StorageError::Unavailable.into())
        );
        let remapped = fixture
            .connect()
            .await
            .with_s3(s3.deployment(DEPLOYMENT_KEY, "replacement"));
        assert_eq!(
            remapped.admin(&host).probe_bucket(&caller, first.id).await,
            Err(StorageError::WrongRoot.into())
        );
        s3.mutate(".prism3d-storage-v1", b"not the saved namespace")
            .await;
        assert_eq!(
            admin
                .rotate_bucket(&caller, first.id, rotated.revision, s3.credentials())
                .await,
            Err(StorageError::WrongRoot.into())
        );
        assert_eq!(registry.location(first.id).await.unwrap(), rotated);
    })
    .await;
}

#[tokio::test]
async fn first_publication_rechecks_bytes_and_known_ambiguous_custody_fails_closed() {
    on_both_engines(async |fixture| {
        let s3 = BucketFixture::fresh().await;
        let registry = fixture
            .connect()
            .await
            .with_s3(s3.deployment(DEPLOYMENT_KEY, &s3.name));
        let (issuer, audience) = bind_caller_audience();
        let host = Host(audience);
        let caller = issuer.issue(prism3d_contracts::host::identity_v1::ProfileId::from(
            Uuid::new_v4(),
        ));
        let admin = registry.admin(&host);
        let location = admin
            .enroll_bucket(&caller, DEPLOYMENT_SLOT, "Immutables", s3.credentials())
            .await
            .unwrap();
        let (grant, access) = bind_owner(Uuid::new_v4().into());
        let objects = registry.objects(access);
        let exact = request(location.id, BYTES);
        objects.reserve(&grant, exact).await.unwrap();
        objects
            .stage(&grant, exact.id, &mut Slice(BYTES))
            .await
            .unwrap();
        objects.verify(&grant, exact.id).await.unwrap();
        let key = s3.object_key().await;
        s3.mutate(&key, &[b'!'; BYTES.len()]).await;
        assert_eq!(
            objects.publish(&grant, exact.id).await,
            Err(StorageError::Unverified)
        );
        assert_eq!(
            objects.write_status(&grant, exact.id).await.unwrap(),
            WriteStatus::Verified
        );

        s3.custody.0.store(true, Ordering::Release);
        assert_eq!(
            admin.probe_bucket(&caller, location.id).await,
            Err(StorageError::Uncertain.into())
        );
        assert_eq!(
            objects.publish(&grant, exact.id).await,
            Err(StorageError::Uncertain)
        );
        assert_eq!(
            objects.reserve(&grant, request(location.id, b"")).await,
            Err(StorageError::Uncertain)
        );
    })
    .await;
}

#[tokio::test]
async fn bucket_reservations_are_bounded_and_short_uploads_do_not_publish_or_consume_another_charge()
 {
    on_both_engines(async |fixture| {
        let s3 = BucketFixture::fresh().await;
        let registry = fixture
            .connect()
            .await
            .with_s3(s3.deployment(DEPLOYMENT_KEY, &s3.name));
        let (issuer, audience) = bind_caller_audience();
        let host = Host(audience);
        let caller = issuer.issue(prism3d_contracts::host::identity_v1::ProfileId::from(
            Uuid::new_v4(),
        ));
        let location = registry
            .admin(&host)
            .enroll_bucket(&caller, DEPLOYMENT_SLOT, "Limited", s3.credentials())
            .await
            .unwrap();
        let (grant, access) = bind_owner(Uuid::new_v4().into());
        let objects = registry.objects(access);
        let exact = request(location.id, BYTES);
        let mut large = request(location.id, b"");
        large.content.bytes = 128 * 1024 * 1024;
        assert_eq!(
            objects.reserve(&grant, large).await,
            Err(StorageError::Capacity)
        );
        objects.reserve(&grant, exact).await.unwrap();
        assert_eq!(
            objects.stage(&grant, exact.id, &mut Slice(b"short")).await,
            Err(StorageError::Unverified)
        );
        assert_eq!(
            objects.reserve(&grant, exact).await.unwrap(),
            WriteStatus::Reserved
        );
        let second = request(location.id, b"");
        objects.reserve(&grant, second).await.unwrap();
        assert_eq!(
            objects.reserve(&grant, request(location.id, b"")).await,
            Err(StorageError::Capacity)
        );
        objects
            .stage(&grant, exact.id, &mut Slice(BYTES))
            .await
            .unwrap();
        objects.verify(&grant, exact.id).await.unwrap();
        assert_eq!(
            objects.publish(&grant, exact.id).await.unwrap().content,
            exact.content
        );
    })
    .await;
}

#[tokio::test]
async fn rotation_can_read_the_marker_without_making_a_denied_upload_complete() {
    on_both_engines(async |fixture| {
        let s3 = BucketFixture::fresh().await;
        let registry = fixture
            .connect()
            .await
            .with_s3(s3.deployment(DEPLOYMENT_KEY, &s3.name));
        let (issuer, audience) = bind_caller_audience();
        let host = Host(audience);
        let caller = issuer.issue(prism3d_contracts::host::identity_v1::ProfileId::from(
            Uuid::new_v4(),
        ));
        let admin = registry.admin(&host);
        let location = admin
            .enroll_bucket(&caller, DEPLOYMENT_SLOT, "Dedicated", s3.credentials())
            .await
            .unwrap();
        s3.deny_candidate_uploads().await;
        let rotated = admin
            .rotate_bucket(&caller, location.id, location.revision, s3.credentials())
            .await
            .unwrap();
        assert_eq!(rotated.id, location.id);
        admin.probe_bucket(&caller, rotated.id).await.unwrap();
        let (grant, access) = bind_owner(Uuid::new_v4().into());
        let objects = registry.objects(access);
        let exact = request(location.id, BYTES);
        objects.reserve(&grant, exact).await.unwrap();
        assert_eq!(
            objects.stage(&grant, exact.id, &mut Slice(BYTES)).await,
            Err(StorageError::Uncertain)
        );
        assert_eq!(
            objects.write_status(&grant, exact.id).await,
            Err(StorageError::Uncertain)
        );
        assert_eq!(
            objects.publish(&grant, exact.id).await,
            Err(StorageError::Uncertain)
        );
        let listing = s3
            .control
            .list_objects_v2()
            .bucket(&s3.name)
            .prefix("objects/")
            .send()
            .await
            .unwrap();
        assert_eq!(listing.key_count(), Some(0));
    })
    .await;
}

#[tokio::test]
async fn scratch_copies_remain_bounded_until_the_readers_are_dropped() {
    on_both_engines(async |fixture| {
        let s3 = BucketFixture::fresh().await;
        let registry = fixture
            .connect()
            .await
            .with_s3(s3.deployment(DEPLOYMENT_KEY, &s3.name));
        let (issuer, audience) = bind_caller_audience();
        let host = Host(audience);
        let caller = issuer.issue(prism3d_contracts::host::identity_v1::ProfileId::from(
            Uuid::new_v4(),
        ));
        let location = registry
            .admin(&host)
            .enroll_bucket(&caller, DEPLOYMENT_SLOT, "Bounded", s3.credentials())
            .await
            .unwrap();
        let (grant, access) = bind_owner(Uuid::new_v4().into());
        let objects = registry.objects(access);
        let exact = request(location.id, BYTES);
        objects.reserve(&grant, exact).await.unwrap();
        objects
            .stage(&grant, exact.id, &mut Slice(BYTES))
            .await
            .unwrap();
        objects.verify(&grant, exact.id).await.unwrap();
        let reference = objects.publish(&grant, exact.id).await.unwrap();
        let range = ByteRange {
            offset: 0,
            length: 1,
        };
        let mut readers = Vec::new();
        for _ in 0..2 {
            readers.push(objects.open_range(&grant, reference, range).await.unwrap());
        }
        assert_eq!(
            objects.open_range(&grant, reference, range).await.err(),
            Some(StorageError::Unavailable)
        );
        let (another, access) = bind_owner(Uuid::new_v4().into());
        let other = registry.objects(access);
        let other_write = request(location.id, BYTES);
        other.reserve(&another, other_write).await.unwrap();
        other
            .stage(&another, other_write.id, &mut Slice(BYTES))
            .await
            .unwrap();
        other.verify(&another, other_write.id).await.unwrap();
        let other_reference = other.publish(&another, other_write.id).await.unwrap();
        for _ in 0..2 {
            readers.push(
                other
                    .open_range(&another, other_reference, range)
                    .await
                    .unwrap(),
            );
        }
        let (third, access) = bind_owner(Uuid::new_v4().into());
        let third_owner = registry.objects(access);
        assert_eq!(
            third_owner.open_range(&third, reference, range).await.err(),
            Some(StorageError::Missing)
        );
        drop(readers.remove(0));
        let mut next = objects.open_range(&grant, reference, range).await.unwrap();
        let mut first = [0];
        assert_eq!(next.read(&mut first).await.unwrap(), 1);
        assert_eq!(first, [BYTES[0]]);
    })
    .await;
}

#[tokio::test]
async fn enrollment_retries_only_if_the_marker_put_never_started() {
    on_both_engines(async |fixture| {
        let s3 = BucketFixture::fresh().await;
        let registry = fixture
            .connect()
            .await
            .with_s3(s3.deployment(DEPLOYMENT_KEY, &s3.name));
        let (issuer, audience) = bind_caller_audience();
        let host = Host(audience);
        let caller = issuer.issue(prism3d_contracts::host::identity_v1::ProfileId::from(
            Uuid::new_v4(),
        ));
        let admin = registry.admin(&host);
        let invalid = BucketCredentials::new(
            Uuid::new_v4().simple().to_string(),
            Uuid::new_v4().simple().to_string(),
        )
        .unwrap();
        assert_eq!(
            admin
                .enroll_bucket(&caller, DEPLOYMENT_SLOT, "Same slot and name", invalid)
                .await,
            Err(StorageError::Unavailable.into())
        );
        s3.deny_uploads(".prism3d-storage-v1").await;
        assert_eq!(
            admin
                .enroll_bucket(
                    &caller,
                    DEPLOYMENT_SLOT,
                    "Same slot and name",
                    s3.credentials()
                )
                .await,
            Err(StorageError::Uncertain.into())
        );
        s3.control
            .delete_bucket_policy()
            .bucket(&s3.name)
            .send()
            .await
            .unwrap();
        assert_eq!(
            admin
                .enroll_bucket(
                    &caller,
                    DEPLOYMENT_SLOT,
                    "Same slot and name",
                    s3.credentials()
                )
                .await,
            Err(AdminError::Conflict)
        );
    })
    .await;
}

#[tokio::test]
async fn losing_the_marker_before_candidate_put_allows_the_exact_stage_retry() {
    on_both_engines(async |fixture| {
        let s3 = BucketFixture::fresh().await;
        let registry = fixture
            .connect()
            .await
            .with_s3(s3.deployment(DEPLOYMENT_KEY, &s3.name));
        let (issuer, audience) = bind_caller_audience();
        let host = Host(audience);
        let caller = issuer.issue(prism3d_contracts::host::identity_v1::ProfileId::from(
            Uuid::new_v4(),
        ));
        let location = registry
            .admin(&host)
            .enroll_bucket(&caller, DEPLOYMENT_SLOT, "Dedicated", s3.credentials())
            .await
            .unwrap();
        let (grant, access) = bind_owner(Uuid::new_v4().into());
        let objects = registry.objects(access);
        let exact = request(location.id, BYTES);
        objects.reserve(&grant, exact).await.unwrap();
        let marker = s3
            .control
            .get_object()
            .bucket(&s3.name)
            .key(".prism3d-storage-v1")
            .send()
            .await
            .unwrap()
            .body
            .collect()
            .await
            .unwrap()
            .into_bytes();
        let (entered, ready) = tokio::sync::oneshot::channel();
        let (resume, until) = tokio::sync::oneshot::channel();
        let mut stream = Paused {
            bytes: Slice(BYTES),
            pause: Some(Pause(entered, until)),
        };
        let replace = async {
            ready.await.unwrap();
            s3.mutate(".prism3d-storage-v1", b"not the enrolled marker")
                .await;
            resume.send(Ok(())).unwrap();
        };
        let (result, ()) = tokio::join!(objects.stage(&grant, exact.id, &mut stream), replace);
        assert_eq!(result, Err(StorageError::WrongRoot));
        assert_eq!(
            objects.write_status(&grant, exact.id).await.unwrap(),
            WriteStatus::Reserved
        );
        s3.control
            .put_object()
            .bucket(&s3.name)
            .key(".prism3d-storage-v1")
            .body(marker.into())
            .send()
            .await
            .unwrap();
        objects
            .stage(&grant, exact.id, &mut Slice(BYTES))
            .await
            .unwrap();
        objects.verify(&grant, exact.id).await.unwrap();
        assert_eq!(
            objects.publish(&grant, exact.id).await.unwrap().content,
            exact.content
        );
    })
    .await;
}
