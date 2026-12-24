use std::io::Read;
use std::sync::Arc;

use flate2::read::GzDecoder;
use prism3d_storage::registry::LocalRegistry;
use sha2::{Digest, Sha256};
use sqlx::sqlite::SqlitePoolOptions;
use uuid::Uuid;

use super::*;
use crate::library::api_error::{PROCESSING_UNAVAILABLE, STORAGE_UNAVAILABLE};

struct Bytes<'a>(&'a [u8]);

impl ByteStream for Bytes<'_> {
    fn read<'a>(&'a mut self, buffer: &'a mut [u8]) -> Operation<'a, usize> {
        Box::pin(async move { Ok(Read::read(&mut self.0, buffer).unwrap()) })
    }
}

struct Library {
    location: BoundLocation,
    _root: TempDir,
    _db: test_support::Postgres,
}

impl Library {
    async fn start() -> Self {
        let root = tempfile::tempdir().unwrap();
        let registry_pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        let registry = LocalRegistry::sqlite(
            registry_pool,
            [("Library".into(), root.path().canonicalize().unwrap())].into(),
        )
        .await
        .unwrap();
        let location = registry.register("Library", "Local").await.unwrap().id;
        let storage = ManagedStorage::from_registry(Uuid::new_v4(), Arc::new(registry), location);
        let db = test_support::postgres().await;
        crate::database::migrate(&db.pool).await.unwrap();
        Self {
            location: BoundLocation::new(storage, location, db.pool.clone()),
            _root: root,
            _db: db,
        }
    }

    async fn put(&self, bytes: &[u8]) -> BlobKey {
        let content = Content {
            bytes: bytes.len() as u64,
            sha256: Sha256::digest(bytes).into(),
        };
        self.location.put(content, &mut Bytes(bytes)).await.unwrap();
        blob_key(content.sha256)
    }
}

fn blob_key(sha256: [u8; 32]) -> BlobKey {
    serde_json::from_value(serde_json::json!(hex::encode(sha256))).unwrap()
}

fn decode(gzip: impl Read) -> Vec<u8> {
    let mut bytes = Vec::new();
    GzDecoder::new(gzip).read_to_end(&mut bytes).unwrap();
    bytes
}

#[tokio::test]
async fn small_previews_include_complete_bytes_only_when_the_gzip_fits() {
    let library = Library::start().await;
    let bytes = b"part payload";
    let key = library.put(bytes).await;
    // The input fits, but even an empty gzip member needs more than 12 bytes.
    assert_eq!(library.location.small(key, 12).await.unwrap(), None);
    let gzip = library.location.small(key, 64).await.unwrap().unwrap();
    assert!(gzip.len() <= 64);
    assert_eq!(decode(gzip.as_slice()), bytes);
}

#[tokio::test]
async fn preview_prefixes_bound_both_stored_and_encoded_bytes() {
    let library = Library::start().await;
    let bytes = b"z".repeat(4096);
    let key = library.put(&bytes).await;
    let gzip = library.location.prefix(key, 128).await.unwrap();
    assert_eq!(decode(gzip.as_slice()), b"z".repeat(128));

    let varying: Vec<u8> = (0..128).collect();
    let key = library.put(&varying).await;
    let full = library.location.small(key, 256).await.unwrap().unwrap();
    assert_eq!(decode(full.as_slice()), varying);
    assert!(full.len() > 128);
    let prefix = library.location.prefix(key, 128).await.unwrap();
    assert_eq!(prefix, full[..128]);
}

#[tokio::test]
async fn package_spools_refuse_parts_outside_the_raw_or_encoded_budget() {
    let library = Library::start().await;
    let bytes = b"part payload";
    let key = library.put(bytes).await;
    assert_package_exceeds_budget(&library, key, 12).await;

    let compressible = b"z".repeat(4096);
    let key = library.put(&compressible).await;
    let spool = library
        .location
        .fetch([key].into_iter(), 4096)
        .await
        .unwrap();
    let gzip = File::open(spool.path().join(key.to_string())).unwrap();
    assert!(gzip.metadata().unwrap().len() <= 128);
    assert_eq!(decode(gzip), compressible);
    // A small gzip still cannot be produced by spooling an oversized raw part.
    assert_package_exceeds_budget(&library, key, 128).await;
}

async fn assert_package_exceeds_budget(library: &Library, key: BlobKey, budget: u64) {
    assert_eq!(
        library
            .location
            .fetch([key].into_iter(), budget)
            .await
            .unwrap_err(),
        STORAGE_UNAVAILABLE
    );
}

#[tokio::test]
async fn a_truncated_range_cannot_become_a_successful_preview() {
    let mut output = Vec::new();
    assert_eq!(
        read_into(&mut Bytes(b"ab"), 3, &mut output).await,
        Err(STORAGE_UNAVAILABLE)
    );
}

#[tokio::test]
async fn a_lost_staged_part_fails_as_a_processing_error_without_publishing_bytes() {
    let library = Library::start().await;
    let key = blob_key(Sha256::digest(b"part payload").into());
    let staging = tempfile::tempdir().unwrap();
    assert_eq!(
        library
            .location
            .put_gzip(key, 12, staging.path().join("lost-part"))
            .await,
        Err(PROCESSING_UNAVAILABLE)
    );
    assert_eq!(library.location.lookup(key).await, Err(STORAGE_UNAVAILABLE));
}
