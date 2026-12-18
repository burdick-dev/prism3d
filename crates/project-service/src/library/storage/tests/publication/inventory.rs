use std::fs::{self, File};
use std::os::unix::fs::symlink;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axum::http::StatusCode;
use tempfile::TempDir;
use uuid::Uuid;

use super::{Backend, DIR, manifest, register, root, success};
use crate::library::storage::eligible_working_path;

const ABC: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

async fn project() -> (TempDir, Backend, Vec<u8>) {
    let dir = root().await;
    let backend = register(&dir).await;
    let receipt = manifest(Uuid::new_v4(), 1);
    fs::create_dir_all(dir.path().join(DIR)).unwrap();
    fs::write(dir.path().join(DIR).join("project.json"), &receipt).unwrap();
    (dir, backend, receipt)
}

fn settled(path: &Path, bytes: &[u8]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, bytes).unwrap();
    File::open(path).unwrap().set_modified(UNIX_EPOCH).unwrap();
}

#[tokio::test]
async fn only_a_verified_complete_directory_can_report_absence() {
    let (dir, backend, receipt) = project().await;
    let path = dir.path().join(DIR);
    let metadata = path.join("project.json");
    assert!(success(backend.scan_working(DIR, &receipt).await).is_empty());
    fs::write(&metadata, manifest(Uuid::new_v4(), 1)).unwrap();
    settled(&path.join("part"), b"abc");
    assert_eq!(
        backend
            .snapshot_working(DIR, "part", ABC, &receipt)
            .await
            .unwrap_err()
            .0,
        StatusCode::CONFLICT
    );
    fs::remove_file(path.join("part")).unwrap();
    assert_eq!(
        backend.scan_working(DIR, &receipt).await.unwrap_err().0,
        StatusCode::CONFLICT
    );
    fs::write(&metadata, b"{}").unwrap();
    assert!(backend.scan_working(DIR, b"{}").await.is_err());
    fs::remove_file(&metadata).unwrap();
    assert!(backend.scan_working(DIR, &receipt).await.is_err());
    fs::remove_dir(&path).unwrap();
    assert!(backend.scan_working(DIR, &receipt).await.is_err());
    assert!(!path.exists());
}

#[tokio::test]
async fn inventory_hashes_native_bytes_inside_the_exact_project_only() {
    let (dir, backend, receipt) = project().await;
    let path = dir.path().join(DIR);
    let name = "Custom subfolder/parts/test~r2.step";
    settled(&path.join(name), b"abc");
    settled(&dir.path().join(format!("{DIR} extra/other")), b"other");
    settled(&path.join(".git/config"), b"hidden");
    settled(&path.join("part.tmp.step"), b"temp");
    settled(&path.join("Documents/credentials.json"), b"private");
    let files = success(backend.scan_working(DIR, &receipt).await);
    let ready: Vec<_> = files.iter().filter(|f| f.sha256.is_some()).collect();
    assert_eq!(ready.len(), 1);
    assert_eq!(ready[0].path, name);
    assert_eq!(ready[0].size, 3);
    assert!(ready[0].settled);
    assert_eq!(ready[0].sha256.as_deref(), Some(ABC));
    let mut copy = success(backend.snapshot_working(DIR, name, ABC, &receipt).await);
    settled(&path.join(name), b"xyz");
    assert_eq!(std::io::read_to_string(&mut copy).unwrap(), "abc");
    assert_eq!(
        backend
            .snapshot_working(DIR, name, ABC, &receipt)
            .await
            .unwrap_err()
            .0,
        StatusCode::CONFLICT
    );
    fs::remove_file(path.join(name)).unwrap();
    assert_eq!(
        backend
            .snapshot_working(DIR, name, ABC, &receipt)
            .await
            .unwrap_err()
            .0,
        StatusCode::CONFLICT
    );
}

#[tokio::test]
async fn unstable_or_unsafe_leaves_are_present_but_cannot_be_imported() {
    let (dir, backend, receipt) = project().await;
    let path = dir.path().join(DIR);
    let outside = dir.path().join("other");
    settled(&outside, b"abc");
    fs::hard_link(&outside, path.join("hard")).unwrap();
    symlink(&outside, path.join("link")).unwrap();
    symlink(dir.path(), path.join("escape")).unwrap();
    assert!(
        std::process::Command::new("mkfifo")
            .arg(path.join("pipe"))
            .status()
            .unwrap()
            .success()
    );
    settled(&path.join("empty"), b"");
    let large = File::create(path.join("large")).unwrap();
    large.set_len(64 * 1024 * 1024 + 1).unwrap();
    large.set_modified(UNIX_EPOCH).unwrap();
    let fresh = path.join("fresh");
    fs::write(&fresh, b"abc").unwrap();
    File::open(fresh)
        .unwrap()
        .set_modified(SystemTime::now() + Duration::from_secs(60))
        .unwrap();
    let files = success(backend.scan_working(DIR, &receipt).await);
    assert_eq!(files.len(), 7);
    assert!(files.iter().all(|f| !f.settled));
    for file in &files {
        assert_eq!(
            file.sha256.as_deref(),
            (file.path == "fresh").then_some(ABC)
        );
        if file.path != "fresh" && file.path != "large" {
            assert_eq!(file.size, 0);
        }
    }
    for name in ["hard", "link", "escape", "pipe", "empty", "large", "fresh"] {
        assert!(files.iter().any(|f| f.path == name));
        assert_eq!(
            backend
                .snapshot_working(DIR, name, ABC, &receipt)
                .await
                .unwrap_err()
                .0,
            StatusCode::CONFLICT
        );
    }
    assert!(
        backend
            .snapshot_working(DIR, "escape/other", ABC, &receipt)
            .await
            .is_err()
    );
}

#[tokio::test]
async fn both_reads_pin_the_mount_project_and_manifest() {
    let (dir, backend, receipt) = project().await;
    let path = dir.path().join(DIR);
    settled(&path.join("file"), b"abc");
    let check = async || {
        assert!(backend.scan_working(DIR, &receipt).await.is_err());
        assert!(
            backend
                .snapshot_working(DIR, "file", ABC, &receipt)
                .await
                .is_err()
        );
    };
    let substituted = async |entry: &Path| {
        let moved = dir.path().join("moved");
        fs::rename(entry, &moved).unwrap();
        symlink(&moved, entry).unwrap();
        check().await;
        fs::remove_file(entry).unwrap();
        fs::rename(&moved, entry).unwrap();
    };
    substituted(&dir.path().join("Projects")).await;
    substituted(&path).await;
    substituted(&path.join("project.json")).await;
    fs::remove_file(dir.path().join(".prism3d-projects")).unwrap();
    check().await;
}

#[tokio::test]
async fn ignored_and_unsafe_paths_cannot_be_selected_even_with_a_matching_hash() {
    let (dir, backend, receipt) = project().await;
    let path = dir.path().join(DIR);
    settled(&path.join("file"), b"abc");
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
        settled(&path.join(name), b"abc");
        assert!(!eligible_working_path(name), "{name}");
        assert!(
            backend
                .snapshot_working(DIR, name, ABC, &receipt)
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
                .snapshot_working(DIR, name, ABC, &receipt)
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
                .snapshot_working(directory, "file", ABC, &receipt)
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
    settled(&path.join("file"), b"abc");
    fs::write(path.join("unsafe\\name"), b"").unwrap();
    assert!(backend.scan_working(DIR, &receipt).await.is_err());
    fs::remove_file(path.join("unsafe\\name")).unwrap();
    settled(&path.join("a/b/c/d/e/f/g/h/file"), b"abc");
    assert!(backend.scan_working(DIR, &receipt).await.is_err());
}

#[tokio::test]
async fn empty_directories_block_import_but_not_missing_children() {
    let (dir, backend, receipt) = project().await;
    fs::create_dir_all(dir.path().join(DIR).join("Models/was.step")).unwrap();
    let files = success(backend.scan_working(DIR, &receipt).await);
    assert_eq!(files.len(), 2);
    assert!(files.iter().any(|f| f.path == "Models/"));
    assert!(files.iter().any(|f| f.path == "Models/was.step/"));
    assert!(
        files
            .iter()
            .all(|f| f.size == 0 && f.sha256.is_none() && !f.settled)
    );
}

#[tokio::test]
async fn ignored_entries_still_count_toward_the_listing_bound() {
    let (dir, backend, receipt) = project().await;
    let path = dir.path().join(DIR);
    for i in 0..crate::library::storage::inventory::ENTRIES {
        fs::write(path.join(format!(".hidden{i}")), b"").unwrap();
    }
    assert!(backend.scan_working(DIR, &receipt).await.is_err());
}
