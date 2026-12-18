use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::os::unix::fs::symlink;
use std::path::Path;
use std::time::{Duration, UNIX_EPOCH};

use axum::http::StatusCode;
use tempfile::TempDir;

use super::{ApiError, list, platform, snapshot};

fn root() -> TempDir {
    // /var in the macOS temp path is itself a symlink.
    tempfile::tempdir_in(std::env::temp_dir().canonicalize().unwrap()).unwrap()
}

fn write(path: &Path, bytes: &[u8], modified: u64) {
    fs::write(path, bytes).unwrap();
    File::open(path)
        .unwrap()
        .set_modified(UNIX_EPOCH + Duration::from_secs(modified))
        .unwrap();
}

fn success<T>(result: Result<T, ApiError>) -> T {
    result.unwrap_or_else(|error| panic!("{}", error.1))
}

#[tokio::test]
async fn only_settled_single_link_3mfs_are_listed_newest_first() {
    let dir = root();
    let path = dir.path();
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
    fs::write(path.join("fresh.3mf"), b"new").unwrap();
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

    let listing = success(list(path, 4).await);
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
    let dir = root();
    let path = dir.path();
    let link = path.join("link");
    let child = path.join("child");
    fs::create_dir(&child).unwrap();
    symlink(path, &link).unwrap();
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
    assert!(!path.join("missing").exists());
    let marker = child.join(".prism3d-projects");
    symlink("missing", &marker).unwrap();
    assert!(list(&child, 4).await.is_err());
    fs::remove_file(&marker).unwrap();
    fs::write(&marker, b"damaged").unwrap();
    assert!(list(&child, 4).await.is_err());
    assert_eq!(fs::read(marker).unwrap(), b"damaged");
}

#[tokio::test]
async fn truncation_keeps_newest_candidates_and_counts_even_unrelated_children() {
    let dir = root();
    let path = dir.path();
    for i in 0..101 {
        write(&path.join(format!("{i}.3mf")), b"x", 100 + i);
    }
    let listing = success(list(path, 1).await);
    assert!(listing.truncated);
    assert_eq!(listing.files.len(), 100);
    assert_eq!(listing.files[0].name, "100.3mf");
    assert_eq!(listing.files[99].name, "1.3mf");

    let other = root();
    for i in 0..1024 {
        File::create(other.path().join(i.to_string())).unwrap();
    }
    assert!(!success(list(other.path(), 1).await).truncated);
    File::create(other.path().join("more")).unwrap();
    assert!(success(list(other.path(), 1).await).truncated);
}

#[tokio::test]
async fn snapshot_is_rewound_independent_and_does_not_modify_the_inbox() {
    let dir = root();
    let path = dir.path();
    let input = path.join("original.3mf");
    write(&input, b"initial", 100);
    let entry = success(list(path, 7).await).files.remove(0);
    let mut copy = success(snapshot(path, &entry.name, &entry.version, 7).await);
    assert_eq!(fs::read_dir(path).unwrap().count(), 1);
    assert_eq!(fs::read(&input).unwrap(), b"initial");
    assert_eq!(success(list(path, 7).await).files[0].version, entry.version);
    fs::write(input, b"changed").unwrap();
    let mut bytes = Vec::new();
    copy.read_to_end(&mut bytes).unwrap();
    assert_eq!(bytes, b"initial");
}

fn stale<T>(result: Result<T, ApiError>) {
    let error = result.err().expect("should have refused this selection");
    assert_eq!(error.0, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(error.1.contains("Inbox"));
    assert!(!error.1.contains("original"));
}

#[tokio::test]
async fn selection_rechecks_name_version_size_and_managed_marker() {
    let dir = root();
    let path = dir.path();
    let name = "original.3mf";
    write(&path.join(name), b"initial", 100);
    let version = success(list(path, 7).await).files.remove(0).version;
    stale(snapshot(path, name, "malformed", 7).await);
    stale(snapshot(path, name, &"0".repeat(64), 7).await);
    stale(snapshot(path, name, &version, 6).await);
    for invalid in ["../original.3mf", "sub/original.3mf", ".hidden.3mf"] {
        stale(snapshot(path, invalid, &version, 7).await);
    }
    fs::write(path.join(".prism3d-projects"), b"marker").unwrap();
    let error = snapshot(path, name, &version, 7).await.unwrap_err();
    assert_eq!(error.0, StatusCode::SERVICE_UNAVAILABLE);
}

#[tokio::test]
async fn moving_the_entire_inbox_or_replacing_a_file_invalidates_the_selection() {
    let dir = root();
    let path = dir.path().join("inbox");
    fs::create_dir(&path).unwrap();
    let name = "original.3mf";
    write(&path.join(name), b"initial", 100);
    let version = success(list(&path, 7).await).files.remove(0).version;
    let moved = dir.path().join("moved");
    fs::rename(&path, &moved).unwrap();
    stale(snapshot(&moved, name, &version, 7).await);
    fs::rename(&moved, &path).unwrap();
    let replacement = dir.path().join("replacement");
    write(&replacement, b"changed", 100);
    fs::rename(replacement, path.join(name)).unwrap();
    stale(snapshot(&path, name, &version, 7).await);
    let new = success(list(&path, 7).await).files.remove(0);
    fs::hard_link(path.join(name), dir.path().join("other")).unwrap();
    stale(snapshot(&path, name, &new.version, 7).await);
    fs::remove_file(path.join(name)).unwrap();
    symlink(dir.path().join("other"), path.join(name)).unwrap();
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

#[tokio::test]
async fn changes_during_copy_invalidate_even_a_complete_read() {
    let dir = root();
    let path = dir.path().join("inbox");
    fs::create_dir(&path).unwrap();
    let name = "original.3mf";
    let file = path.join(name);
    write(&file, b"first", 100);
    let version = success(list(&path, 5).await).files.remove(0).version;
    let grow = OnWrite(Some(|| fs::write(&file, b"longer").unwrap()));
    stale(platform::copy(&path, name, &version, 5, grow));

    write(&file, b"first", 100);
    let version = success(list(&path, 5).await).files.remove(0).version;
    let replace_root = OnWrite(Some(|| {
        fs::rename(&path, dir.path().join("old")).unwrap();
        fs::create_dir(&path).unwrap();
        write(&file, b"other", 100);
    }));
    stale(platform::copy(&path, name, &version, 5, replace_root));
}
