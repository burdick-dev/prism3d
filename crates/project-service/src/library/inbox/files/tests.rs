use std::fs::{self, File};
use std::io::{self, Write};
use std::os::unix::fs::symlink;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axum::http::StatusCode;
use tempfile::TempDir;
use tokio::fs as async_fs;
use tokio::io::AsyncReadExt;
use tokio::task::spawn_blocking;

use super::{ApiError, list, platform, snapshot};

fn root() -> TempDir {
    // /var in the macOS temp path is itself a symlink.
    tempfile::tempdir_in(std::env::temp_dir().canonicalize().unwrap()).unwrap()
}

async fn inbox_with(setup: impl FnOnce(&Path) + Send + 'static) -> TempDir {
    spawn_blocking(move || {
        let dir = root();
        setup(dir.path());
        dir
    })
    .await
    .unwrap()
}

fn write(path: &Path, bytes: &[u8], modified: u64) {
    fs::write(path, bytes).unwrap();
    File::open(path)
        .unwrap()
        .set_modified(UNIX_EPOCH + Duration::from_secs(modified))
        .unwrap();
}

async fn contents(copy: File) -> Vec<u8> {
    let mut bytes = Vec::new();
    async_fs::File::from_std(copy)
        .read_to_end(&mut bytes)
        .await
        .unwrap();
    bytes
}

fn success<T>(result: Result<T, ApiError>) -> T {
    result.unwrap_or_else(|error| panic!("{}", error.1))
}

#[tokio::test]
async fn future_mtime_allows_a_snapshot_but_a_fresh_write_does_not() {
    let name = "clock-skew.3mf";
    let future = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
        + 3600;
    let dir = inbox_with(move |path| write(&path.join(name), b"model", future)).await;
    let path = dir.path();
    let listing = success(list(path, 5).await);
    assert_eq!(listing.files.len(), 1);
    let entry = &listing.files[0];
    assert_eq!(entry.name, name);
    assert_eq!(entry.modified_at, future as i64);
    let copy = success(snapshot(path, name, &entry.version, 5).await);
    assert_eq!(contents(copy).await, b"model");

    async_fs::write(path.join(name), b"other").await.unwrap();
    assert!(success(list(path, 5).await).files.is_empty());
    stale(snapshot(path, name, &entry.version, 5).await);
}

fn mixed_files(path: &Path) {
    write(&path.join("A.3mf"), b"old", 100);
    write(&path.join("Z.3MF"), b"new!", 200);
    for name in [
        ".hidden.3mf",
        "model.3mf.part",
        "model.partial.3mf",
        "x:bad.3mf",
        "x\\bad.3mf",
        "other.stl",
    ] {
        write(&path.join(name), b"skip", 300);
    }
    write(&path.join("empty.3mf"), b"", 300);
    write(&path.join("large.3mf"), b"large", 300);
    let nested = path.join("folder.3mf");
    fs::create_dir(&nested).unwrap();
    write(&nested.join("inside.3mf"), b"deep", 300);
    symlink(nested.join("inside.3mf"), path.join("link.3mf")).unwrap();
    fs::hard_link(nested.join("inside.3mf"), path.join("hard.3mf")).unwrap();
    assert!(
        std::process::Command::new("mkfifo")
            .arg(path.join("pipe.3mf"))
            .status()
            .unwrap()
            .success()
    );

    fs::write(path.join("fresh.3mf"), b"new").unwrap();
}

#[tokio::test]
async fn only_settled_single_link_3mfs_are_listed_newest_first() {
    let dir = inbox_with(mixed_files).await;
    let listing = success(list(dir.path(), 4).await);
    assert!(!listing.truncated);
    let entries: Vec<_> = listing
        .files
        .iter()
        .map(|e| (e.name.as_str(), e.size, e.modified_at))
        .collect();
    assert_eq!(entries, [("Z.3MF", 4, 200), ("A.3mf", 3, 100)]);
    assert!(!serde_json::to_string(&listing).unwrap().contains('/'));
}

#[tokio::test]
async fn roots_must_be_real_directories_without_any_managed_marker() {
    let dir = spawn_blocking(root).await.unwrap();
    let path = dir.path();
    let link = path.join("link");
    let child = path.join("child");
    async_fs::create_dir(&child).await.unwrap();
    async_fs::symlink(path, &link).await.unwrap();
    for bad in [
        link.join("child"),
        link,
        child.join(".."),
        path.join("missing"),
    ] {
        let error = list(&bad, 4).await.err().unwrap();
        assert_eq!(error.0, StatusCode::SERVICE_UNAVAILABLE);
        assert!(!error.1.contains('/'));
    }
    assert!(!async_fs::try_exists(path.join("missing")).await.unwrap());
    let marker = child.join(".prism3d-projects");
    async_fs::symlink("missing", &marker).await.unwrap();
    assert!(list(&child, 4).await.is_err());
    async_fs::remove_file(&marker).await.unwrap();
    async_fs::write(&marker, b"damaged").await.unwrap();
    assert!(list(&child, 4).await.is_err());
    assert_eq!(async_fs::read(marker).await.unwrap(), b"damaged");
}

#[test]
fn truncation_keeps_newest_candidates_and_counts_even_unrelated_children() {
    let dir = root();
    let path = dir.path();
    for i in 0..101 {
        write(&path.join(format!("{i}.3mf")), b"x", 100 + i);
    }
    let listing = success(platform::scan(path, 1));
    assert!(listing.truncated);
    assert_eq!(listing.files.len(), 100);
    assert_eq!(listing.files[0].name, "100.3mf");
    assert_eq!(listing.files[99].name, "1.3mf");

    let other = root();
    for i in 0..1024 {
        File::create(other.path().join(i.to_string())).unwrap();
    }
    assert!(!success(platform::scan(other.path(), 1)).truncated);
    File::create(other.path().join("more")).unwrap();
    assert!(success(platform::scan(other.path(), 1)).truncated);
}

#[tokio::test]
async fn snapshot_is_rewound_independent_and_does_not_modify_the_inbox() {
    let dir = inbox_with(|path| write(&path.join("original.3mf"), b"initial", 100)).await;
    let path = dir.path();
    let input = path.join("original.3mf");
    let entry = success(list(path, 7).await).files.remove(0);
    let copy = success(snapshot(path, &entry.name, &entry.version, 7).await);
    let mut files = async_fs::read_dir(path).await.unwrap();
    assert_eq!(files.next_entry().await.unwrap().unwrap().path(), input);
    assert!(files.next_entry().await.unwrap().is_none());
    assert_eq!(async_fs::read(&input).await.unwrap(), b"initial");
    assert_eq!(success(list(path, 7).await).files[0].version, entry.version);
    async_fs::write(input, b"changed").await.unwrap();
    assert_eq!(contents(copy).await, b"initial");
}

fn stale<T>(result: Result<T, ApiError>) {
    let error = result.err().expect("should have refused this selection");
    assert_eq!(error.0, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(error.1.contains("Inbox"));
    assert!(!error.1.contains("original"));
}

#[tokio::test]
async fn selection_rechecks_name_version_size_and_managed_marker() {
    let name = "original.3mf";
    let dir = inbox_with(move |path| write(&path.join(name), b"initial", 100)).await;
    let path = dir.path();
    let version = success(list(path, 7).await).files.remove(0).version;
    stale(snapshot(path, name, "malformed", 7).await);
    stale(snapshot(path, name, &"0".repeat(64), 7).await);
    stale(snapshot(path, name, &version, 6).await);
    for invalid in ["../original.3mf", "sub/original.3mf", ".hidden.3mf"] {
        stale(snapshot(path, invalid, &version, 7).await);
    }
    async_fs::write(path.join(".prism3d-projects"), b"marker")
        .await
        .unwrap();
    let error = snapshot(path, name, &version, 7).await.unwrap_err();
    assert_eq!(error.0, StatusCode::SERVICE_UNAVAILABLE);
}

#[tokio::test]
async fn moving_the_entire_inbox_or_replacing_a_file_invalidates_the_selection() {
    let name = "original.3mf";
    let dir = inbox_with(move |root| {
        let path = root.join("inbox");
        fs::create_dir(&path).unwrap();
        write(&path.join(name), b"initial", 100);
        write(&root.join("replacement"), b"changed", 100);
    })
    .await;
    let path = dir.path().join("inbox");
    let version = success(list(&path, 7).await).files.remove(0).version;
    let moved = dir.path().join("moved");
    async_fs::rename(&path, &moved).await.unwrap();
    stale(snapshot(&moved, name, &version, 7).await);
    async_fs::rename(&moved, &path).await.unwrap();
    let replacement = dir.path().join("replacement");
    async_fs::rename(replacement, path.join(name))
        .await
        .unwrap();
    stale(snapshot(&path, name, &version, 7).await);
    let new = success(list(&path, 7).await).files.remove(0);
    async_fs::hard_link(path.join(name), dir.path().join("other"))
        .await
        .unwrap();
    stale(snapshot(&path, name, &new.version, 7).await);
    async_fs::remove_file(path.join(name)).await.unwrap();
    async_fs::symlink(dir.path().join("other"), path.join(name))
        .await
        .unwrap();
    stale(snapshot(&path, name, &new.version, 7).await);
}

// Perform a real filesystem change during the copy without timing a racing thread.
struct OnWrite<F>(Option<F>);

impl<F: FnOnce()> Write for OnWrite<F> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if let Some(change) = self.0.take() {
            change();
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn changes_during_copy_invalidate_even_a_complete_read() {
    let dir = root();
    let path = dir.path().join("inbox");
    fs::create_dir(&path).unwrap();
    let name = "original.3mf";
    let file = path.join(name);
    write(&file, b"first", 100);
    let version = success(platform::scan(&path, 5)).files.remove(0).version;
    let grow = OnWrite(Some(|| fs::write(&file, b"longer").unwrap()));
    stale(platform::copy(&path, name, &version, 5, grow));

    write(&file, b"first", 100);
    let version = success(platform::scan(&path, 5)).files.remove(0).version;
    let replace_root = OnWrite(Some(|| {
        fs::rename(&path, dir.path().join("old")).unwrap();
        fs::create_dir(&path).unwrap();
        write(&file, b"other", 100);
    }));
    stale(platform::copy(&path, name, &version, 5, replace_root));
}
