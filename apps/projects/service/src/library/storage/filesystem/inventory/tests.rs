use axum::http::StatusCode;
use uuid::Uuid;

use super::*;
use crate::library::storage::{filesystem::Filesystem, run};

const DIRECTORY: &str = "Projects/Desk bracket [a2bc1234abcd]";
const RECEIPT: &[u8] = br#"{"project_id":"3670468d-10b1-443d-9ade-3829a18e3cdb","generation":1}"#;

async fn fixture() -> (tempfile::TempDir, LocalWorkspace) {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().canonicalize().unwrap();
    let filesystem = Filesystem::open(&path, Uuid::new_v4(), true).await.unwrap();
    (temp, filesystem.workspace())
}

#[tokio::test]
async fn inspection_rechecks_the_fixed_workspace_after_reading() {
    let (temp, workspace) = fixture().await;
    let path = temp.path().canonicalize().unwrap();
    assert_eq!(
        verify_manifest(workspace.clone(), DIRECTORY, RECEIPT)
            .await
            .unwrap_err()
            .0,
        StatusCode::CONFLICT
    );
    assert!(!path.join("Projects").exists());

    let project = path.join(DIRECTORY);
    tokio::fs::create_dir_all(&project).await.unwrap();
    tokio::fs::write(project.join(MANIFEST), RECEIPT)
        .await
        .unwrap();
    let live = path.join("Projects");
    let moved = path.join("moved");
    let stale = inspect(workspace.clone(), DIRECTORY, RECEIPT, move |_, _| {
        std::fs::rename(&live, &moved)?;
        std::fs::create_dir(&live)?;
        std::fs::rename(moved.join(project.file_name().unwrap()), &project)
    })
    .await;
    assert_eq!(stale.unwrap_err().0, StatusCode::CONFLICT);
    verify_manifest(workspace, DIRECTORY, RECEIPT)
        .await
        .unwrap();
}

#[tokio::test]
async fn a_storage_root_lost_during_inspection_is_unavailable_not_an_external_edit() {
    let (temp, workspace) = fixture().await;
    let path = temp.path().canonicalize().unwrap();
    let project = path.join(DIRECTORY);
    tokio::fs::create_dir_all(&project).await.unwrap();
    tokio::fs::write(project.join(MANIFEST), RECEIPT)
        .await
        .unwrap();
    let marker = path.join(read_only::MARKER);
    let moved = marker.with_extension("offline");
    let lost = inspect(workspace.clone(), DIRECTORY, RECEIPT, {
        let marker = marker.clone();
        let moved = moved.clone();
        move |_, _| std::fs::rename(marker, moved)
    })
    .await;
    assert_eq!(lost.unwrap_err().0, StatusCode::SERVICE_UNAVAILABLE);
    tokio::fs::rename(moved, marker).await.unwrap();
    verify_manifest(workspace, DIRECTORY, RECEIPT)
        .await
        .unwrap();
}

#[tokio::test]
async fn cancelled_scan_stops_hashing_and_releases_its_worker() {
    static WORKERS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);
    let (started, ready) = tokio::sync::oneshot::channel();
    let (release, stalled) = std::sync::mpsc::channel();
    let (finished, result) = tokio::sync::oneshot::channel();
    let (temp, workspace) = fixture().await;
    let scan = tokio::spawn(run(&WORKERS, "scan", move || {
        let dir = InventoryDirectory(
            workspace
                .open(WorkspaceMode::Create)
                .map_err(io::Error::other)?,
        );
        std::fs::write(temp.path().join("Projects/model.step"), [1; 4096])?;
        let before = dir.0.stat("model.step")?;
        started.send(()).unwrap();
        stalled.recv().unwrap();
        let mut output = Vec::new();
        let read = dir.copy("model.step", &before, &mut output);
        finished
            .send((read.err().map(|e| e.kind()), output.len()))
            .unwrap();
        Ok(())
    }));
    ready.await.unwrap();
    scan.abort();
    assert!(matches!(scan.await, Err(err) if err.is_cancelled()));
    release.send(()).unwrap();
    assert_eq!(result.await.unwrap(), (Some(ErrorKind::TimedOut), 0));
    drop(WORKERS.acquire().await.unwrap());
    assert!(run(&WORKERS, "next", || Ok(())).await.is_ok());
}

// macOS refuses to create such a name, so only Linux can hold one.
#[cfg(target_os = "linux")]
#[tokio::test]
async fn a_name_that_is_not_utf8_fails_the_scan_instead_of_being_skipped_or_renamed() {
    use std::os::unix::ffi::OsStrExt;
    let (temp, workspace) = fixture().await;
    let dir = InventoryDirectory(workspace.open(WorkspaceMode::Create).unwrap());
    let name = std::ffi::OsStr::from_bytes(b"caf\xe9.stl");
    tokio::fs::write(temp.path().join("Projects").join(name), b"solid")
        .await
        .unwrap();
    let mut scan = Scan {
        directory: "projects/bracket",
        remaining: inventory::ENTRIES,
        files: Vec::new(),
    };
    let refused = scan.visit(&dir, "").map_err(|error| error.kind());
    assert_eq!(refused, Err(ErrorKind::InvalidData));
    assert_eq!(scan.files.len(), 0);
}
