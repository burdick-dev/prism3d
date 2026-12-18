mod publication;

use std::io::{Cursor, Write};
use std::os::unix::fs::MetadataExt;
use std::path::Path;

use flate2::{Compression, GzBuilder};
use futures_util::future::{join_all, try_join_all};
use tempfile::TempDir;
use tokio::task::spawn_blocking;
use uuid::Uuid;
use zip::{ZipWriter, write::SimpleFileOptions};

use super::{ApiError, Backend, Limits, StagedPackage};
use crate::three_mf;

fn success<T>(result: Result<T, ApiError>) -> T {
    result.unwrap_or_else(|error| panic!("{}", error.1))
}

async fn root() -> TempDir {
    // On macOS the system temp directory is under /var, itself a symlink.
    spawn_blocking(|| tempfile::tempdir_in(std::env::temp_dir().canonicalize().unwrap()).unwrap())
        .await
        .unwrap()
}

async fn entry_count(path: &Path) -> usize {
    let mut entries = tokio::fs::read_dir(path).await.unwrap();
    let mut count = 0;
    while entries.next_entry().await.unwrap().is_some() {
        count += 1;
    }
    count
}

#[tokio::test]
async fn readding_the_same_root_recovers_its_identity_without_replacing_it() {
    let dir = root().await;
    let path = dir.path();
    let id = success(Backend::filesystem_id(path).await);
    assert!(Backend::filesystem(path, id, false).await.is_err());
    let backend = success(Backend::filesystem(path, id, true).await);
    assert!(backend.available().await);
    let other_id = Uuid::new_v4();
    for initialize in [false, true] {
        assert!(
            Backend::filesystem(path, other_id, initialize)
                .await
                .is_err()
        );
    }
    assert_eq!(success(Backend::filesystem_id(path).await), id);
    success(Backend::filesystem(path, id, true).await);
    success(Backend::filesystem(path, id, false).await);
    assert_eq!(entry_count(path).await, 1);
}

#[tokio::test]
async fn registration_requires_an_existing_dedicated_directory_without_symlinks() {
    let dir = root().await;
    let path = dir.path();
    let missing = path.join("missing");
    let other = root().await;
    let link = path.join("link");
    tokio::fs::symlink(other.path(), &link).await.unwrap();
    tokio::fs::create_dir(other.path().join("nested"))
        .await
        .unwrap();
    for invalid in [
        Path::new("relative"),
        &missing,
        path,
        &link,
        &link.join("nested"),
        &other.path().join("nested/.."),
    ] {
        assert!(
            Backend::filesystem(invalid, Uuid::new_v4(), true)
                .await
                .is_err()
        );
    }
    assert!(!tokio::fs::try_exists(missing).await.unwrap());
    assert_eq!(entry_count(path).await, 1);
}

#[tokio::test]
async fn missing_invalid_and_symlink_markers_fail_closed_even_for_an_open_backend() {
    let dir = root().await;
    let path = dir.path();
    let id = Uuid::new_v4();
    let backend = success(Backend::filesystem(path, id, true).await);
    let marker = path.join(".prism3d-projects");
    let outside = root().await;
    let original = outside.path().join("original");
    tokio::fs::rename(&marker, &original).await.unwrap();
    assert!(!backend.available().await);
    assert!(Backend::filesystem(path, id, false).await.is_err());
    assert!(!tokio::fs::try_exists(&marker).await.unwrap());
    tokio::fs::symlink(&original, &marker).await.unwrap();
    assert!(!backend.available().await);
    assert!(Backend::filesystem_id(path).await.is_err());
    tokio::fs::remove_file(&marker).await.unwrap();
    tokio::fs::write(&marker, b"damaged").await.unwrap();
    assert!(Backend::filesystem_id(path).await.is_err());
    assert!(Backend::filesystem(path, id, true).await.is_err());
    assert_eq!(tokio::fs::read(marker).await.unwrap(), b"damaged");
}

pub(super) fn package() -> StagedPackage {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, contents) in [
        ("[Content_Types].xml", "<Types/>"),
        ("_rels/.rels", "<Relationships/>"),
        ("3D/model.model", "<model/>"),
        ("3D/copy.model", "<model/>"),
    ] {
        zip.start_file(name, SimpleFileOptions::default()).unwrap();
        zip.write_all(contents.as_bytes()).unwrap();
    }
    three_mf::stage(zip.finish().unwrap(), Limits::default()).unwrap()
}

async fn register(dir: &TempDir) -> Backend {
    success(Backend::filesystem(dir.path(), Uuid::new_v4(), true).await)
}

async fn stored_package() -> (TempDir, Backend, StagedPackage) {
    let dir = root().await;
    let backend = register(&dir).await;
    let staged = spawn_blocking(package).await.unwrap();
    success(backend.put(&staged).await);
    (dir, backend, staged)
}

#[tokio::test]
async fn concurrent_imports_and_a_move_preserve_gzip_blobs_once_per_digest() {
    let staged = spawn_blocking(package).await.unwrap();
    let manifest = staged.manifest();
    let source = root().await;
    let backend = register(&source).await;
    let (one, two) = tokio::join!(backend.put(&staged), backend.put(&staged));
    success(one);
    success(two);
    assert_eq!(entry_count(source.path()).await, 4);
    let fetched = success(backend.fetch(manifest, Limits::default()).await);
    let destination = root().await;
    let moved = register(&destination).await;
    success(moved.put_parts(manifest, fetched.path()).await);
    spawn_blocking(move || drop(fetched)).await.unwrap();
    let key = manifest.parts()[0].digest();
    let blob = destination.path().join(key.to_string());
    let original = tokio::fs::metadata(&blob).await.unwrap().ino();
    success(moved.put(&staged).await);
    assert_eq!(tokio::fs::metadata(&blob).await.unwrap().ino(), original);
    assert_eq!(entry_count(destination.path()).await, 4);
    let copied = success(moved.fetch(manifest, Limits::default()).await);
    join_all(staged.blobs().map(async |(key, path)| {
        let (expected, moved, original) = tokio::try_join!(
            tokio::fs::read(path),
            tokio::fs::read(copied.path().join(key.to_string())),
            tokio::fs::read(source.path().join(key.to_string())),
        )
        .unwrap();
        assert_eq!(moved, expected);
        assert_eq!(original, expected);
    }))
    .await;
    spawn_blocking(move || {
        three_mf::rebuild(staged.manifest(), Cursor::new(Vec::new()), |key| {
            std::fs::File::open(copied.path().join(key.to_string()))
        })
        .unwrap();
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn previews_distinguish_a_too_large_part_from_a_bounded_prefix() {
    let (_dir, backend, staged) = stored_package().await;
    let key = staged.manifest().parts()[0].digest();
    let (_, path) = staged.blobs().find(|(digest, _)| *digest == key).unwrap();
    let bytes = tokio::fs::read(path).await.unwrap();
    let size = bytes.len() as u64;
    assert_eq!(success(backend.read_small_part(key, size - 1).await), None);
    assert_eq!(success(backend.read_part_prefix(key, 3).await), bytes[..3]);
    assert_eq!(success(backend.read_part_prefix(key, 0).await), b"");
    assert_eq!(
        success(backend.read_part_prefix(key, size + 1).await),
        bytes
    );
    assert_eq!(
        success(backend.read_small_part(key, size).await),
        Some(bytes)
    );
}

#[tokio::test]
async fn fetch_enforces_the_aggregate_spool_bound_not_just_each_blob_size() {
    let (dir, backend, staged) = stored_package().await;
    let blobs = staged.manifest().blob_keys();
    try_join_all(blobs.map(|key| tokio::fs::write(dir.path().join(key.to_string()), [0; 1500])))
        .await
        .unwrap();
    let limits = Limits {
        expanded_bytes: 100,
        entries: 4,
        ..Limits::default()
    };
    assert!(backend.fetch(staged.manifest(), limits).await.is_err());
}

#[tokio::test]
async fn neither_reads_nor_dedup_accept_linked_or_non_regular_blobs() {
    let (dir, backend, staged) = stored_package().await;
    let key = staged.manifest().blob_keys().next().unwrap();
    let blob = dir.path().join(key.to_string());
    tokio::fs::remove_file(&blob).await.unwrap();
    let other = root().await;
    let outside = other.path().join("original");
    tokio::fs::write(&outside, b"private").await.unwrap();
    tokio::fs::symlink(&outside, &blob).await.unwrap();
    assert!(backend.read_small_part(key, 100).await.is_err());
    assert!(backend.read_part_prefix(key, 3).await.is_err());
    assert!(
        backend
            .fetch(staged.manifest(), Limits::default())
            .await
            .is_err()
    );
    assert!(backend.put(&staged).await.is_err());
    assert_eq!(tokio::fs::read_link(&blob).await.unwrap(), outside);
    tokio::fs::remove_file(&blob).await.unwrap();
    tokio::fs::hard_link(&outside, &blob).await.unwrap();
    assert!(backend.read_small_part(key, 100).await.is_err());
    assert!(backend.put(&staged).await.is_err());
    tokio::fs::remove_file(&blob).await.unwrap();
    tokio::fs::create_dir(&blob).await.unwrap();
    assert!(backend.put(&staged).await.is_err());
    assert_eq!(tokio::fs::read(outside).await.unwrap(), b"private");
}

#[tokio::test]
async fn an_already_resolved_backend_cannot_read_or_write_a_replacement_mount() {
    let dir = root().await;
    let backend = register(&dir).await;
    let (replacement, _, staged) = stored_package().await;
    let key = staged.manifest().parts()[0].digest();
    let marker = ".prism3d-projects";
    tokio::fs::rename(replacement.path().join(marker), dir.path().join(marker))
        .await
        .unwrap();
    tokio::fs::write(dir.path().join(key.to_string()), b"wrong mount")
        .await
        .unwrap();
    assert!(!backend.available().await);
    assert!(backend.read_small_part(key, 100).await.is_err());
    assert!(backend.put(&staged).await.is_err());
    assert_eq!(entry_count(dir.path()).await, 2);
}

#[tokio::test]
async fn move_refuses_a_link_in_place_of_the_spool_or_a_spooled_part() {
    let (_source, source, staged) = stored_package().await;
    let manifest = staged.manifest();
    let spool = success(source.fetch(manifest, Limits::default()).await);
    let dir = root().await;
    let backend = register(&dir).await;
    let other = root().await;
    let link = other.path().join("spool");
    tokio::fs::symlink(spool.path(), &link).await.unwrap();
    assert!(backend.put_parts(manifest, &link).await.is_err());
    let key = manifest.blob_keys().next().unwrap();
    let file = spool.path().join(key.to_string());
    let outside = other.path().join("original");
    tokio::fs::rename(&file, &outside).await.unwrap();
    tokio::fs::symlink(outside, file).await.unwrap();
    assert!(backend.put_parts(manifest, spool.path()).await.is_err());
    spawn_blocking(move || assert!(super::open_fetched(&spool, key).is_err()))
        .await
        .unwrap();
    assert_eq!(entry_count(dir.path()).await, 1);
}

fn gzip(bytes: &[u8]) -> Vec<u8> {
    let mut encoder = GzBuilder::new()
        .mtime(123)
        .write(Vec::new(), Compression::none());
    encoder.write_all(bytes).unwrap();
    encoder.finish().unwrap()
}

#[tokio::test]
async fn dedup_preserves_a_different_gzip_encoding_of_the_named_payload() {
    let (dir, backend, staged) = stored_package().await;
    let key = staged.manifest().parts()[0].digest();
    let path = dir.path().join(key.to_string());
    let same = gzip(b"<Types/>");
    assert_ne!(tokio::fs::read(&path).await.unwrap(), same);
    tokio::fs::write(&path, &same).await.unwrap();
    success(backend.put(&staged).await);
    assert_eq!(tokio::fs::read(&path).await.unwrap(), same);
}

async fn assert_dedup_rejects(invalid: Vec<u8>) {
    let (dir, backend, staged) = stored_package().await;
    let manifest = staged.manifest();
    let spool = success(backend.fetch(manifest, Limits::default()).await);
    let path = dir.path().join(manifest.parts()[0].digest().to_string());
    tokio::fs::write(&path, &invalid).await.unwrap();
    assert!(backend.put(&staged).await.is_err());
    assert!(backend.put_parts(manifest, spool.path()).await.is_err());
    assert_eq!(tokio::fs::read(&path).await.unwrap(), invalid);
}

#[tokio::test]
async fn dedup_rejects_non_gzip_bytes() {
    assert_dedup_rejects(b"not gzip".to_vec()).await;
}

#[tokio::test]
async fn dedup_rejects_a_different_payload() {
    assert_dedup_rejects(gzip(b"<Other/>")).await;
}

#[tokio::test]
async fn dedup_rejects_a_bad_crc() {
    let mut bytes = gzip(b"<Types/>");
    let trailer = bytes.len() - 8;
    bytes[trailer] ^= 1;
    assert_dedup_rejects(bytes).await;
}

#[tokio::test]
async fn dedup_rejects_a_truncated_stream() {
    let mut bytes = gzip(b"<Types/>");
    bytes.pop();
    assert_dedup_rejects(bytes).await;
}

#[tokio::test]
async fn dedup_rejects_a_second_gzip_member() {
    assert_dedup_rejects([gzip(b"<Types/>"), gzip(b"another member")].concat()).await;
}
