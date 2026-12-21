use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axum::http::StatusCode;
use futures_util::{StreamExt, TryStreamExt, stream};
use tempfile::TempDir;
use tokio::fs::File;
use tokio::io::AsyncReadExt;
use tokio::process::Command;
use uuid::Uuid;

use super::{Backend, DIR, manifest, register, root, success};
use crate::library::storage::eligible_working_path;
use crate::library::storage::inventory::ENTRIES;

const ABC: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

async fn project() -> (TempDir, Backend, Vec<u8>) {
    let dir = root().await;
    let backend = register(&dir).await;
    let receipt = manifest(Uuid::new_v4(), 1);
    let path = dir.path().join(DIR);
    tokio::fs::create_dir_all(&path).await.unwrap();
    tokio::fs::write(path.join("project.json"), &receipt)
        .await
        .unwrap();
    (dir, backend, receipt)
}

async fn write_dated(path: &Path, bytes: &[u8], modified: SystemTime) {
    tokio::fs::create_dir_all(path.parent().unwrap())
        .await
        .unwrap();
    tokio::fs::write(path, bytes).await.unwrap();
    let file = File::open(path).await.unwrap();
    file.set_modified(modified).await.unwrap();
}

async fn settled(path: &Path, bytes: &[u8]) {
    write_dated(path, bytes, UNIX_EPOCH).await;
}

#[tokio::test]
async fn only_a_verified_complete_directory_can_report_absence() {
    let (dir, backend, receipt) = project().await;
    let path = dir.path().join(DIR);
    let metadata = path.join("project.json");
    success(backend.verify_manifest(DIR, &receipt).await);
    assert!(success(backend.scan_working(DIR, &receipt).await).is_empty());
    tokio::fs::write(&metadata, manifest(Uuid::new_v4(), 1))
        .await
        .unwrap();
    super::conflict(backend.verify_manifest(DIR, &receipt).await);
    settled(&path.join("part"), b"abc").await;
    assert_eq!(
        backend
            .snapshot_working(DIR, "part", ABC, &receipt, 0)
            .await
            .unwrap_err()
            .0,
        StatusCode::CONFLICT
    );
    tokio::fs::remove_file(path.join("part")).await.unwrap();
    assert_eq!(
        backend.scan_working(DIR, &receipt).await.unwrap_err().0,
        StatusCode::CONFLICT
    );
    tokio::fs::write(&metadata, b"{}").await.unwrap();
    assert!(backend.scan_working(DIR, b"{}").await.is_err());
    tokio::fs::remove_file(&metadata).await.unwrap();
    assert!(backend.scan_working(DIR, &receipt).await.is_err());
    tokio::fs::remove_dir(&path).await.unwrap();
    assert!(backend.scan_working(DIR, &receipt).await.is_err());
    assert!(!tokio::fs::try_exists(&path).await.unwrap());
}

#[tokio::test]
async fn a_rewrite_with_identical_bytes_restarts_the_quiet_period() {
    let (dir, backend, receipt) = project().await;
    let path = dir.path().join(DIR).join("part.step");
    settled(&path, b"abc").await;
    let files = success(backend.scan_working(DIR, &receipt).await);
    assert!(files[0].quiet_seconds >= 3600);
    write_dated(&path, b"abc", SystemTime::now() - Duration::from_secs(10)).await;
    let snapshot = backend
        .snapshot_working(DIR, "part.step", ABC, &receipt, 3600)
        .await;
    assert_eq!(snapshot.unwrap_err().0, StatusCode::CONFLICT);
}

#[tokio::test]
async fn inventory_hashes_native_bytes_inside_the_exact_project_only() {
    let (dir, backend, receipt) = project().await;
    let path = dir.path().join(DIR);
    let name = "Custom subfolder/parts/test~r2.step";
    settled(&path.join(name), b"abc").await;
    settled(&dir.path().join(format!("{DIR} extra/other")), b"other").await;
    settled(&path.join(".git/config"), b"hidden").await;
    settled(&path.join("part.tmp.step"), b"temp").await;
    settled(&path.join("Documents/credentials.json"), b"private").await;
    let files = success(backend.scan_working(DIR, &receipt).await);
    let ready: Vec<_> = files.iter().filter(|f| f.sha256.is_some()).collect();
    assert_eq!(ready.len(), 1);
    assert_eq!(ready[0].path, name);
    assert_eq!(ready[0].size, 3);
    assert!(ready[0].settled());
    assert_eq!(ready[0].sha256.as_deref(), Some(ABC));
    let copy = success(backend.snapshot_working(DIR, name, ABC, &receipt, 0).await);
    settled(&path.join(name), b"xyz").await;
    let mut contents = String::new();
    File::from_std(copy)
        .read_to_string(&mut contents)
        .await
        .unwrap();
    assert_eq!(contents, "abc");
    assert_eq!(
        backend
            .snapshot_working(DIR, name, ABC, &receipt, 0)
            .await
            .unwrap_err()
            .0,
        StatusCode::CONFLICT
    );
    tokio::fs::remove_file(path.join(name)).await.unwrap();
    assert_eq!(
        backend
            .snapshot_working(DIR, name, ABC, &receipt, 0)
            .await
            .unwrap_err()
            .0,
        StatusCode::CONFLICT
    );
}

async fn unstable_and_unsafe_leaves(root: &Path) {
    let path = root.join(DIR);
    let outside = root.join("other");
    settled(&outside, b"abc").await;
    tokio::fs::hard_link(&outside, path.join("hard"))
        .await
        .unwrap();
    tokio::fs::symlink(&outside, path.join("link"))
        .await
        .unwrap();
    tokio::fs::symlink(root, path.join("escape")).await.unwrap();
    assert!(
        Command::new("mkfifo")
            .arg(path.join("pipe"))
            .status()
            .await
            .unwrap()
            .success()
    );
    settled(&path.join("empty"), b"").await;
    let future = SystemTime::now() + Duration::from_secs(60);
    write_dated(&path.join("fresh"), b"abc", future).await;
}

#[tokio::test]
async fn settled_files_above_the_old_upload_limit_are_scanned() {
    let (dir, backend, receipt) = project().await;
    let large = File::create(dir.path().join(DIR).join("large.step"))
        .await
        .unwrap();
    // A large import must not prevent scanning the entire directory.
    let size = 256 * 1024 * 1024 + 1;
    large.set_len(size).await.unwrap();
    large.set_modified(UNIX_EPOCH).await.unwrap();
    let files = success(backend.scan_working(DIR, &receipt).await);
    assert_eq!(files[0].size, size);
    assert!(files[0].settled());
    assert!(files[0].sha256.is_some());
}

#[tokio::test]
async fn unstable_or_unsafe_leaves_are_present_but_cannot_be_imported() {
    let (dir, backend, receipt) = project().await;
    unstable_and_unsafe_leaves(dir.path()).await;
    let files = success(backend.scan_working(DIR, &receipt).await);
    let expected = [
        ("hard", 0, None),
        ("link", 0, None),
        ("escape", 0, None),
        ("pipe", 0, None),
        ("empty", 0, None),
        ("fresh", 3, Some(ABC)),
    ];
    assert_eq!(files.len(), expected.len());
    for (name, size, digest) in expected {
        let file = files.iter().find(|f| f.path == name).expect(name);
        assert!(!file.settled(), "{name}");
        assert_eq!(file.size, size, "{name}");
        assert_eq!(file.sha256.as_deref(), digest, "{name}");
        assert_eq!(
            backend
                .snapshot_working(DIR, name, ABC, &receipt, 0)
                .await
                .unwrap_err()
                .0,
            StatusCode::CONFLICT,
            "{name}"
        );
    }
    assert!(
        backend
            .snapshot_working(DIR, "escape/other", ABC, &receipt, 0)
            .await
            .is_err()
    );
}

#[tokio::test]
async fn both_reads_pin_the_mount_project_and_manifest() {
    let (dir, backend, receipt) = project().await;
    let path = dir.path().join(DIR);
    settled(&path.join("file"), b"abc").await;
    let check = async || {
        assert!(backend.scan_working(DIR, &receipt).await.is_err());
        assert!(
            backend
                .snapshot_working(DIR, "file", ABC, &receipt, 0)
                .await
                .is_err()
        );
    };
    let substituted = async |entry: &Path| {
        let moved = dir.path().join("moved");
        tokio::fs::rename(entry, &moved).await.unwrap();
        tokio::fs::symlink(&moved, entry).await.unwrap();
        check().await;
        tokio::fs::remove_file(entry).await.unwrap();
        tokio::fs::rename(&moved, entry).await.unwrap();
    };
    substituted(&dir.path().join("Projects")).await;
    substituted(&path).await;
    substituted(&path.join("project.json")).await;
    tokio::fs::remove_file(dir.path().join(".prism3d-projects"))
        .await
        .unwrap();
    check().await;
}

#[tokio::test]
async fn ignored_and_unsafe_paths_cannot_be_selected_even_with_a_matching_hash() {
    let (dir, backend, receipt) = project().await;
    let path = dir.path().join(DIR);
    settled(&path.join("file"), b"abc").await;
    for name in [
        ".hidden",
        "x/.folder/file",
        "~$book",
        "file~",
        "copy.part",
        "copy.tmp.step",
        "part.FCStd1",
        "part.FCBak",
        "part.FCStd.lock",
        "a.BAK",
        "a.swp",
        "id_rsa",
        "token.pem",
        "x/credentials.json",
        "storage.key",
        "name.crdownload",
    ] {
        settled(&path.join(name), b"abc").await;
        assert!(!eligible_working_path(name), "{name}");
        assert!(
            backend
                .snapshot_working(DIR, name, ABC, &receipt, 0)
                .await
                .is_err(),
            "{name}"
        );
    }
    for name in [
        "../file",
        "/file",
        "x//file",
        "./file",
        "x\\file",
        "project.json",
    ] {
        assert!(!eligible_working_path(name), "{name}");
        assert!(
            backend
                .snapshot_working(DIR, name, ABC, &receipt, 0)
                .await
                .is_err(),
            "{name}"
        );
    }
    for directory in [
        "Projects",
        "Projects/..",
        "parts/sha256",
        &format!("{DIR}/."),
    ] {
        assert!(backend.scan_working(directory, &receipt).await.is_err());
        assert!(
            backend
                .snapshot_working(directory, "file", ABC, &receipt, 0)
                .await
                .is_err()
        );
    }
    assert!(eligible_working_path("Custom folder/part~2.FCStd"));
}

#[tokio::test]
async fn an_unsafe_or_too_deep_enumeration_cannot_yield_partial_results() {
    let (dir, backend, receipt) = project().await;
    let path = dir.path().join(DIR);
    settled(&path.join("file"), b"abc").await;
    tokio::fs::write(path.join("unsafe\\name"), b"")
        .await
        .unwrap();
    assert!(backend.scan_working(DIR, &receipt).await.is_err());
    tokio::fs::remove_file(path.join("unsafe\\name"))
        .await
        .unwrap();
    settled(&path.join("a/b/c/d/e/f/g/h/file"), b"abc").await;
    assert!(backend.scan_working(DIR, &receipt).await.is_err());
}

#[tokio::test]
async fn empty_directories_block_import_but_not_missing_children() {
    let (dir, backend, receipt) = project().await;
    tokio::fs::create_dir_all(dir.path().join(DIR).join("Models/was.step"))
        .await
        .unwrap();
    let files = success(backend.scan_working(DIR, &receipt).await);
    assert_eq!(files.len(), 2);
    assert!(files.iter().any(|f| f.path == "Models/"));
    assert!(files.iter().any(|f| f.path == "Models/was.step/"));
    assert!(
        files
            .iter()
            .all(|f| f.size == 0 && f.sha256.is_none() && !f.settled())
    );
}

#[tokio::test]
async fn ignored_entries_still_count_toward_the_listing_bound() {
    let (dir, backend, receipt) = project().await;
    let path = dir.path().join(DIR);
    // project.json already occupies one entry in the listing.
    stream::iter(1..ENTRIES)
        .map(|i| tokio::fs::write(path.join(format!(".hidden{i}")), b""))
        .buffer_unordered(16)
        .try_collect::<()>()
        .await
        .unwrap();
    assert!(success(backend.scan_working(DIR, &receipt).await).is_empty());
    tokio::fs::write(path.join(".overflow"), b"").await.unwrap();
    assert_eq!(
        backend.scan_working(DIR, &receipt).await.unwrap_err().0,
        StatusCode::CONFLICT
    );
    tokio::task::spawn_blocking(move || dir.close())
        .await
        .unwrap()
        .unwrap();
}
