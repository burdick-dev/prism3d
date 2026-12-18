use std::fs;
use std::io::{Cursor, Read, Write};
use std::os::unix::fs::{MetadataExt, symlink};
use std::path::Path;

use flate2::{Compression, GzBuilder};
use tempfile::{TempDir, tempdir};
use uuid::Uuid;
use zip::{ZipWriter, write::SimpleFileOptions};

use super::{ApiError, Backend, Limits, StagedPackage};
use crate::three_mf;

fn success<T>(result: Result<T, ApiError>) -> T {
    result.unwrap_or_else(|error| panic!("{}", error.1))
}

fn root() -> TempDir {
    // On macOS the system temp directory is under /var, itself a symlink.
    tempfile::tempdir_in(std::env::temp_dir().canonicalize().unwrap()).unwrap()
}

#[tokio::test]
async fn readding_the_same_root_recovers_its_identity_without_replacing_it() {
    let dir = root();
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
    assert_eq!(fs::read_dir(path).unwrap().count(), 1);
}

#[tokio::test]
async fn registration_requires_an_existing_dedicated_directory_without_symlinks() {
    let dir = root();
    let path = dir.path();
    let missing = path.join("missing");
    let other = root();
    let link = path.join("link");
    symlink(other.path(), &link).unwrap();
    fs::create_dir(other.path().join("nested")).unwrap();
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
    assert!(!missing.exists());
    assert_eq!(fs::read_dir(path).unwrap().count(), 1);
}

#[tokio::test]
async fn missing_invalid_and_symlink_markers_fail_closed_even_for_an_open_backend() {
    let dir = root();
    let path = dir.path();
    let id = Uuid::new_v4();
    let backend = success(Backend::filesystem(path, id, true).await);
    let marker = path.join(".prism3d-projects");
    let outside = tempdir().unwrap();
    let original = outside.path().join("original");
    fs::rename(&marker, &original).unwrap();
    assert!(!backend.available().await);
    assert!(Backend::filesystem(path, id, false).await.is_err());
    assert!(!marker.exists());
    symlink(&original, &marker).unwrap();
    assert!(!backend.available().await);
    assert!(Backend::filesystem_id(path).await.is_err());
    fs::remove_file(&marker).unwrap();
    fs::write(&marker, b"damaged").unwrap();
    assert!(Backend::filesystem_id(path).await.is_err());
    assert!(Backend::filesystem(path, id, true).await.is_err());
    assert_eq!(fs::read(marker).unwrap(), b"damaged");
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

#[tokio::test]
async fn concurrent_imports_and_a_move_preserve_gzip_blobs_once_per_digest() {
    let staged = package();
    let manifest = staged.manifest();
    let source = root();
    let backend = register(&source).await;
    let (one, two) = tokio::join!(backend.put(&staged), backend.put(&staged));
    success(one);
    success(two);
    assert_eq!(fs::read_dir(source.path()).unwrap().count(), 4);
    let fetched = success(backend.fetch(manifest, Limits::default()).await);
    let destination = root();
    let moved = register(&destination).await;
    success(moved.put_parts(manifest, fetched.path()).await);
    drop(fetched);
    let key = manifest.parts()[0].digest();
    let blob = destination.path().join(key.to_string());
    let original = blob.metadata().unwrap().ino();
    success(moved.put(&staged).await);
    assert_eq!(blob.metadata().unwrap().ino(), original);
    assert_eq!(fs::read_dir(destination.path()).unwrap().count(), 4);
    let copied = success(moved.fetch(manifest, Limits::default()).await);
    three_mf::rebuild(manifest, Cursor::new(Vec::new()), |key| {
        fs::File::open(copied.path().join(key.to_string()))
    })
    .unwrap();
    for (key, path) in staged.blobs() {
        let expected = fs::read(path).unwrap();
        assert_eq!(
            fs::read(copied.path().join(key.to_string())).unwrap(),
            expected
        );
        assert_eq!(
            fs::read(source.path().join(key.to_string())).unwrap(),
            expected
        );
    }
}

#[tokio::test]
async fn previews_distinguish_a_too_large_part_from_a_bounded_prefix() {
    let staged = package();
    let dir = root();
    let backend = register(&dir).await;
    success(backend.put(&staged).await);
    let key = staged.manifest().parts()[0].digest();
    let mut bytes = Vec::new();
    staged
        .open_blob(key)
        .unwrap()
        .read_to_end(&mut bytes)
        .unwrap();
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
    let staged = package();
    let dir = root();
    let backend = register(&dir).await;
    success(backend.put(&staged).await);
    for key in staged.manifest().blob_keys() {
        let file = fs::File::create(dir.path().join(key.to_string())).unwrap();
        file.set_len(1500).unwrap();
    }
    let limits = Limits {
        expanded_bytes: 100,
        entries: 4,
        ..Limits::default()
    };
    assert!(backend.fetch(staged.manifest(), limits).await.is_err());
}

#[tokio::test]
async fn neither_reads_nor_dedup_accept_linked_or_non_regular_blobs() {
    let dir = root();
    let backend = register(&dir).await;
    let staged = package();
    let key = staged.manifest().blob_keys().next().unwrap();
    let blob = dir.path().join(key.to_string());
    success(backend.put(&staged).await);
    fs::remove_file(&blob).unwrap();
    let outside = tempfile::NamedTempFile::new().unwrap();
    fs::write(outside.path(), b"private").unwrap();
    symlink(outside.path(), &blob).unwrap();
    assert!(backend.read_small_part(key, 100).await.is_err());
    assert!(backend.read_part_prefix(key, 3).await.is_err());
    assert!(
        backend
            .fetch(staged.manifest(), Limits::default())
            .await
            .is_err()
    );
    assert!(backend.put(&staged).await.is_err());
    assert_eq!(fs::read_link(&blob).unwrap(), outside.path());
    fs::remove_file(&blob).unwrap();
    fs::hard_link(outside.path(), &blob).unwrap();
    assert!(backend.read_small_part(key, 100).await.is_err());
    assert!(backend.put(&staged).await.is_err());
    fs::remove_file(&blob).unwrap();
    fs::create_dir(&blob).unwrap();
    assert!(backend.put(&staged).await.is_err());
    assert_eq!(fs::read(outside.path()).unwrap(), b"private");
}

#[tokio::test]
async fn an_already_resolved_backend_cannot_read_or_write_a_replacement_mount() {
    let dir = root();
    let backend = register(&dir).await;
    let staged = package();
    let key = staged.manifest().parts()[0].digest();
    let replacement = root();
    success(register(&replacement).await.put(&staged).await);
    let marker = ".prism3d-projects";
    fs::rename(replacement.path().join(marker), dir.path().join(marker)).unwrap();
    fs::write(dir.path().join(key.to_string()), b"wrong mount").unwrap();
    assert!(!backend.available().await);
    assert!(backend.read_small_part(key, 100).await.is_err());
    assert!(backend.put(&staged).await.is_err());
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
}

#[tokio::test]
async fn move_refuses_a_link_in_place_of_the_spool_or_a_spooled_part() {
    let staged = package();
    let manifest = staged.manifest();
    let dir = root();
    let backend = register(&dir).await;
    let spool = root();
    for (key, path) in staged.blobs() {
        fs::copy(path, spool.path().join(key.to_string())).unwrap();
    }
    let other = root();
    let link = other.path().join("spool");
    symlink(spool.path(), &link).unwrap();
    assert!(backend.put_parts(manifest, &link).await.is_err());
    let key = manifest.blob_keys().next().unwrap();
    let file = spool.path().join(key.to_string());
    let outside = other.path().join("original");
    fs::rename(&file, &outside).unwrap();
    symlink(outside, file).unwrap();
    assert!(backend.put_parts(manifest, spool.path()).await.is_err());
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
}

fn gzip(bytes: &[u8]) -> Vec<u8> {
    let mut encoder = GzBuilder::new()
        .mtime(123)
        .write(Vec::new(), Compression::none());
    encoder.write_all(bytes).unwrap();
    encoder.finish().unwrap()
}

#[tokio::test]
async fn dedup_requires_the_named_payload_and_one_complete_valid_gzip_stream() {
    let staged = package();
    let dir = root();
    let backend = register(&dir).await;
    success(backend.put(&staged).await);
    let manifest = staged.manifest();
    let spool = success(backend.fetch(manifest, Limits::default()).await);
    let path = dir.path().join(manifest.parts()[0].digest().to_string());
    let same = gzip(b"<Types/>");
    assert_ne!(fs::read(&path).unwrap(), same);
    fs::write(&path, &same).unwrap();
    success(backend.put(&staged).await);
    assert_eq!(fs::read(&path).unwrap(), same);

    let mut bad_crc = same.clone();
    bad_crc[same.len() - 8] ^= 1;
    for invalid in [
        b"not gzip".to_vec(),
        gzip(b"<Other/>"),
        bad_crc,
        same[..same.len() - 1].to_vec(),
        [same, gzip(b"another member")].concat(),
    ] {
        fs::write(&path, &invalid).unwrap();
        assert!(backend.put(&staged).await.is_err());
        assert!(backend.put_parts(manifest, spool.path()).await.is_err());
        assert_eq!(fs::read(&path).unwrap(), invalid);
    }
}
