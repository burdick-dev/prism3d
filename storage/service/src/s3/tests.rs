//! The crate-private transport is exercised against a real, disposable RustFS.

use std::io::{Seek, SeekFrom, Write};
use std::sync::Arc;

use tokio::io::{AsyncReadExt, AsyncSeekExt};

use super::*;

#[path = "../../tests/common/rustfs.rs"]
mod rustfs;

use rustfs::Rustfs;

impl Rustfs {
    fn destination(&self) -> Destination {
        let name = format!("storage-{}", Uuid::new_v4().simple());
        private_destination(&self.endpoint, "us-east-1", &name).unwrap()
    }

    fn transport(&self, destination: &Destination, marker: Uuid) -> Bucket {
        Bucket::new(destination, &self.access, &self.secret, marker)
    }
}

struct Fixture {
    server: Arc<Rustfs>,
    destination: Destination,
    bucket: Bucket,
}

impl Fixture {
    async fn fresh() -> Self {
        let server = Rustfs::shared().await;
        let destination = server.destination();
        let bucket = server.transport(&destination, Uuid::new_v4());
        // Only the fixture provisions buckets. Production transport never creates one.
        bucket
            .client
            .create_bucket()
            .bucket(destination.bucket())
            .send()
            .with_subscriber(tracing::Dispatch::none())
            .await
            .unwrap();
        Self {
            server,
            destination,
            bucket,
        }
    }

    async fn enrolled() -> Self {
        let fixture = Self::fresh().await;
        assert_eq!(fixture.bucket.enroll().await, Ok(()));
        fixture
    }

    async fn stored(&self, key: &str) -> Vec<u8> {
        self.bucket
            .fetch(key)
            .await
            .unwrap()
            .unwrap()
            .body
            .collect()
            .await
            .unwrap()
            .into_bytes()
            .to_vec()
    }
}

fn spool(bytes: &[u8]) -> StdFile {
    let mut file = tempfile::tempfile().unwrap();
    file.write_all(bytes).unwrap();
    file.seek(SeekFrom::End(0)).unwrap();
    file
}

async fn read_spool(file: &mut File) -> Vec<u8> {
    file.seek(SeekFrom::Start(0)).await.unwrap();
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).await.unwrap();
    bytes
}

#[tokio::test]
async fn a_disagreeing_response_body_never_fills_beyond_the_requested_spool() {
    for payload in [b"ab".as_slice(), b"abcX".as_slice()] {
        let answer = GetObjectOutput::builder()
            .content_length(3)
            .body(ByteStream::from_static(payload))
            .build();
        let mut output = File::from_std(tempfile::tempfile().unwrap());
        assert_eq!(
            copy_exact(answer, 3, &mut output).await,
            Err(StorageError::Unverified)
        );
        assert_eq!(
            read_spool(&mut output).await,
            &payload[..payload.len().min(3)]
        );
    }
}

#[tokio::test]
async fn a_failed_copy_does_not_truncate_away_the_scratch_reservation() {
    let answer = GetObjectOutput::builder()
        .content_length(3)
        .body(ByteStream::from_static(b"ab"))
        .build();
    let mut output = File::from_std(spool(b"\0\0\0"));
    assert_eq!(
        copy_exact(answer, 3, &mut output).await,
        Err(StorageError::Unverified)
    );
    assert_eq!(output.metadata().await.unwrap().len(), 3);
}

#[tokio::test]
async fn an_unwritable_output_is_not_a_verified_copy() {
    let source = tempfile::NamedTempFile::new().unwrap();
    let mut output = tokio::fs::File::open(source.path()).await.unwrap();
    let body = GetObjectOutput::builder()
        .content_length(1)
        .body(ByteStream::from_static(b"x"))
        .build();
    assert_eq!(
        copy_exact(body, 1, &mut output).await,
        Err(StorageError::Unavailable)
    );
    assert_eq!(output.metadata().await.unwrap().len(), 0);
}

#[tokio::test]
async fn lost_post_put_identity_is_not_evidence_of_success_or_safe_retry() {
    let fixture = Fixture::enrolled().await;
    let wrong = fixture
        .server
        .transport(&fixture.destination, Uuid::new_v4());
    assert_eq!(wrong.verify().await, Err(StorageError::WrongRoot));
    assert_eq!(wrong.confirm_put().await, Err(StorageError::Uncertain));
}

#[tokio::test]
async fn enrollment_fails_closed_if_the_empty_listing_cannot_be_checked() {
    let fixture = Fixture::fresh().await;
    let denied = Bucket::new(
        &fixture.destination,
        "not-registered",
        "different-credential",
        Uuid::new_v4(),
    );
    assert_eq!(
        denied.enroll().await,
        Err(PutFailure::BeforePut(StorageError::Unavailable))
    );
    assert_eq!(fixture.bucket.verify().await, Err(StorageError::WrongRoot));
}

#[tokio::test]
async fn upload_above_the_single_put_ceiling_is_rejected_before_contacting_the_destination() {
    let fixture = Fixture::fresh().await;
    for size in [5 * 1024 * 1024 * 1024 + 1, u64::MAX] {
        assert_eq!(
            fixture
                .bucket
                .put(Uuid::new_v4().into(), spool(b"small"), size)
                .await,
            Err(PutFailure::BeforePut(StorageError::Capacity))
        );
    }
    assert_eq!(fixture.bucket.verify().await, Err(StorageError::WrongRoot));
}

#[test]
fn alternate_success_statuses_cannot_acknowledge_the_exact_requested_s3_operation() {
    assert!(require_full_response(200).is_ok());
    assert!(require_full_response(404).is_ok());
    for alternate in [201, 204, 206] {
        assert!(require_full_response(alternate).is_err());
    }
}

fn private_destination(
    endpoint: &str,
    region: &str,
    bucket: &str,
) -> Result<Destination, StorageError> {
    Destination::new(endpoint, region, bucket, S3Transport::TrustedPrivateHttp)
}

#[test]
fn plaintext_requires_the_trusted_private_network_opt_in() {
    assert_eq!(
        Destination::new(
            "http://rustfs",
            "us-east-1",
            "storage",
            S3Transport::default()
        ),
        Err(StorageError::Conflict)
    );
    assert_eq!(
        private_destination("http://rustfs", "us-east-1", "storage")
            .unwrap()
            .endpoint(),
        "http://rustfs"
    );
}

#[test]
fn destination_rejects_non_origins_and_unsafe_path_components() {
    let user_info = format!("http://fixture:{}@rustfs", Uuid::new_v4().simple());
    for endpoint in [
        "",
        "ftp://rustfs",
        user_info.as_str(),
        "http://@rustfs",
        "http://rustfs/%2e",
        "http://rustfs/.",
        "http://rustfs?",
        "http://rustfs#",
        "http://rustfs:65536",
        "http://rustfs:",
        "http://rustfs:0",
        "http://rustfs\n",
        "http:///rustfs",
        "http://[not-an-ip]",
    ] {
        assert_eq!(
            private_destination(endpoint, "us-east-1", "storage"),
            Err(StorageError::Conflict)
        );
    }
    assert_eq!(
        private_destination("http://rustfs", "us-east-1", "../storage"),
        Err(StorageError::Conflict)
    );
    assert_eq!(
        private_destination("http://rustfs", "invalid/region", "storage"),
        Err(StorageError::Conflict)
    );
}

#[test]
fn fingerprint_binds_the_normalized_origin_bucket_and_region() {
    let original = Destination::new(
        "https://RUSTFS.:443/",
        "us-east-1",
        "storage",
        S3Transport::Tls,
    )
    .unwrap();
    let canonical =
        Destination::new("https://rustfs.", "us-east-1", "storage", S3Transport::Tls).unwrap();
    assert_eq!(original.endpoint(), "https://rustfs.");
    assert_eq!(original.fingerprint(), canonical.fingerprint());
    for other in [
        Destination::new(
            "https://rustfs.:9000",
            "us-east-1",
            "storage",
            S3Transport::Tls,
        ),
        Destination::new("https://rustfs.", "us-west-2", "storage", S3Transport::Tls),
        Destination::new("https://rustfs.", "us-east-1", "another", S3Transport::Tls),
    ] {
        assert_ne!(original.fingerprint(), other.unwrap().fingerprint());
    }
}

#[test]
fn debug_does_not_expose_either_credential() {
    let destination = private_destination("http://127.0.0.1", "us-east-1", "storage").unwrap();
    let access = Uuid::new_v4().simple().to_string();
    let secret = Uuid::new_v4().simple().to_string();
    let bucket = Bucket::new(&destination, &access, &secret, Uuid::nil());
    let rendered = format!("{bucket:?}");
    assert!(!rendered.contains(&access) && !rendered.contains(&secret));
}

#[tokio::test]
async fn enrollment_installs_the_exact_marker_but_never_adopts_it() {
    let fixture = Fixture::fresh().await;
    let marker = Uuid::from_u128(0x01234567_89ab_cdef_0123_456789abcdef);
    let bucket = fixture.server.transport(&fixture.destination, marker);
    assert_eq!(bucket.verify().await, Err(StorageError::WrongRoot));
    assert_eq!(bucket.enroll().await, Ok(()));
    assert_eq!(
        fixture.stored(".prism3d-storage-v1").await,
        b"01234567-89ab-cdef-0123-456789abcdef"
    );
    assert_eq!(bucket.verify().await, Ok(()));
    assert_eq!(
        bucket.enroll().await,
        Err(PutFailure::BeforePut(StorageError::Conflict))
    );
    assert_eq!(
        fixture.bucket.enroll().await,
        Err(PutFailure::BeforePut(StorageError::Conflict))
    );
    assert_eq!(fixture.bucket.verify().await, Err(StorageError::WrongRoot));
}

#[tokio::test]
async fn a_marker_with_trailing_data_does_not_verify() {
    let fixture = Fixture::fresh().await;
    let marker = format!("{}\n", fixture.bucket.marker);
    fixture
        .bucket
        .put_new(".prism3d-storage-v1", 37, marker.into_bytes().into())
        .await
        .unwrap();
    assert_eq!(fixture.bucket.verify().await, Err(StorageError::WrongRoot));
}

#[tokio::test]
async fn an_unmarked_nonempty_bucket_is_not_enrolled() {
    let fixture = Fixture::fresh().await;
    fixture
        .bucket
        .put_new("prior-object", 4, ByteStream::from_static(b"keep"))
        .await
        .unwrap();
    assert_eq!(
        fixture.bucket.enroll().await,
        Err(PutFailure::BeforePut(StorageError::Conflict))
    );
    assert_eq!(fixture.bucket.verify().await, Err(StorageError::WrongRoot));
    assert_eq!(fixture.stored("prior-object").await, b"keep");
}

#[tokio::test]
async fn missing_bucket_and_refused_credentials_do_not_prove_a_missing_marker() {
    let fixture = Fixture::enrolled().await;
    let missing = fixture.server.destination();
    let missing = fixture.server.transport(&missing, fixture.bucket.marker);
    assert_eq!(missing.verify().await, Err(StorageError::Unavailable));
    let denied = Bucket::new(
        &fixture.destination,
        &fixture.server.access,
        "fixture-incorrect-secret",
        fixture.bucket.marker,
    );
    assert_eq!(denied.verify().await, Err(StorageError::Unavailable));
}

#[tokio::test]
async fn a_second_put_cannot_replace_the_candidate_at_the_same_key() {
    let fixture = Fixture::enrolled().await;
    let id = ObjectId::from(Uuid::from_u128(23));
    let bucket = &fixture.bucket;
    assert_eq!(bucket.put(id, spool(b"\x00abc\xff"), 5).await, Ok(()));
    assert_eq!(
        bucket.put(id, spool(b"other"), 5).await,
        Err(PutFailure::AfterAttempt(StorageError::Conflict))
    );
    let key = format!(
        "objects/{}/00000000-0000-0000-0000-000000000017",
        bucket.marker
    );
    assert_eq!(fixture.stored(&key).await, b"\x00abc\xff");
    let mut output = File::from_std(spool(b"was a longer spool"));
    assert_eq!(bucket.get(id, 5, &mut output).await, Ok(()));
    assert_eq!(read_spool(&mut output).await, b"\x00abc\xff");
}

#[tokio::test]
async fn a_zero_byte_candidate_reads_back_as_an_empty_spool() {
    let fixture = Fixture::enrolled().await;
    let id = ObjectId::from(Uuid::from_u128(24));
    let mut output = File::from_std(spool(b"old spool"));
    assert_eq!(fixture.bucket.put(id, spool(b""), 0).await, Ok(()));
    assert_eq!(fixture.bucket.get(id, 0, &mut output).await, Ok(()));
    assert_eq!(read_spool(&mut output).await, b"");
}

#[tokio::test]
async fn size_disagreement_does_not_create_a_candidate_or_change_the_output_spool() {
    let fixture = Fixture::enrolled().await;
    let id = ObjectId::from(Uuid::from_u128(25));
    let bucket = &fixture.bucket;
    let mut output = File::from_std(spool(b"unchanged"));
    for size in [2, 4] {
        assert_eq!(
            bucket.put(id, spool(b"abc"), size).await,
            Err(PutFailure::BeforePut(StorageError::Unverified))
        );
    }
    assert_eq!(
        bucket.get(id, 3, &mut output).await,
        Err(StorageError::Missing)
    );
    assert_eq!(bucket.put(id, spool(b"abc"), 3).await, Ok(()));
    for size in [2, 4] {
        assert_eq!(
            bucket.get(id, size, &mut output).await,
            Err(StorageError::Unverified)
        );
    }
    assert_eq!(read_spool(&mut output).await, b"unchanged");
}

#[tokio::test]
async fn a_wrong_marker_refuses_both_object_operations() {
    let fixture = Fixture::enrolled().await;
    let wrong = fixture.server.transport(&fixture.destination, Uuid::nil());
    let id = ObjectId::from(Uuid::from_u128(26));
    let mut output = File::from_std(spool(b"unchanged"));
    assert_eq!(
        wrong.put(id, spool(b"abc"), 3).await,
        Err(PutFailure::BeforePut(StorageError::WrongRoot))
    );
    assert_eq!(
        wrong.get(id, 3, &mut output).await,
        Err(StorageError::WrongRoot)
    );
    assert_eq!(read_spool(&mut output).await, b"unchanged");
    assert_eq!(
        fixture.bucket.get(id, 3, &mut output).await,
        Err(StorageError::Missing)
    );
}
