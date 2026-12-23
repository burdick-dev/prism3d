use std::fs::File;
use std::io::{self, ErrorKind, Read, Seek, Write};

use prism3d_storage::registry::{
    LocalWorkspace, OpenWorkspaceError, WorkspaceDirectory, WorkspaceMode,
};
use rustix::fs::FileType;
use rustix::fs::Stat;

use super::{ApiError, blocking, workspace_relative};
use crate::library::storage::{Observed, inventory, publication::MANIFEST, read_only};
use crate::library::worker::Reader;
use crate::three_mf;

pub(in crate::library::storage) async fn verify_manifest(
    workspace: LocalWorkspace,
    directory: &str,
    expected: &[u8],
) -> Result<(), ApiError> {
    inspect(workspace, directory, expected, |_, _| Ok(())).await
}

pub(in crate::library::storage) async fn scan_working(
    workspace: LocalWorkspace,
    directory: &str,
    expected: &[u8],
) -> Result<Vec<Observed>, ApiError> {
    inspect(workspace, directory, expected, |project, directory| {
        let mut scan = Scan {
            directory,
            remaining: inventory::ENTRIES,
            files: Vec::new(),
        };
        scan.visit(project, "")?;
        Ok(scan.files)
    })
    .await
}

pub(in crate::library::storage) async fn snapshot_working(
    workspace: LocalWorkspace,
    directory: &str,
    path: &str,
    sha256: &str,
    expected: &[u8],
    minimum: u64,
) -> Result<File, ApiError> {
    let (path, sha256) = (path.to_owned(), sha256.to_owned());
    inspect(workspace, directory, expected, move |project, _| {
        let mut copy = tempfile::tempfile()?;
        project.snapshot(&path, &sha256, minimum, &mut copy)?;
        copy.rewind()?;
        Ok(copy)
    })
    .await
}

async fn inspect<T: Send + 'static>(
    workspace: LocalWorkspace,
    directory: &str,
    expected: &[u8],
    read: impl FnOnce(&InventoryDirectory, &str) -> io::Result<T> + Send + 'static,
) -> Result<T, ApiError> {
    let (directory, expected) = (directory.to_owned(), expected.to_owned());
    blocking("inspect working directory", move || {
        let opened = match workspace.open(WorkspaceMode::Existing) {
            Ok(opened) => opened,
            Err(OpenWorkspaceError::Root(error)) => return Err(error.into()),
            Err(OpenWorkspaceError::Directory(error)) => return Ok(Err(error)),
        };
        Ok(check_inspection(
            &workspace, opened, &directory, &expected, read,
        ))
    })
    .await?
    .map_err(read_error)
}

fn check_inspection<T>(
    workspace: &LocalWorkspace,
    opened: WorkspaceDirectory,
    directory: &str,
    expected: &[u8],
    read: impl FnOnce(&InventoryDirectory, &str) -> io::Result<T>,
) -> io::Result<T> {
    let name = workspace_relative(directory)?;
    let project = InventoryDirectory(opened.child(name, WorkspaceMode::Existing)?);
    let before = project.0.metadata()?;
    let manifest = project.check_manifest(expected)?;
    let result = read(&project, directory)?;
    // The open project may no longer be reachable by its old name.
    let reached = workspace
        .open(WorkspaceMode::Existing)
        .map_err(|error| match error {
            // Losing the destination during I/O is unavailability, not a user edit.
            OpenWorkspaceError::Root(cause) => io::Error::other(cause),
            OpenWorkspaceError::Directory(cause) => cause,
        })?;
    same_workspace(&opened, &reached)?;
    let current = InventoryDirectory(reached.child(name, WorkspaceMode::Existing)?);
    unchanged(&before, &current.0.metadata()?)?;
    unchanged(&manifest, &current.check_manifest(expected)?)?;
    Ok(result)
}

fn read_error(error: io::Error) -> ApiError {
    match error.kind() {
        ErrorKind::InvalidData | ErrorKind::NotFound | ErrorKind::NotADirectory => {
            inventory::changed()
        }
        _ => ApiError::storage("read working directory"),
    }
}

/// A file's size in bytes. A negative size saturates, so it is refused as too large to hash.
fn byte_size(stat: &Stat) -> u64 {
    u64::try_from(stat.st_size).unwrap_or(u64::MAX)
}

fn unchanged(before: &Stat, after: &Stat) -> io::Result<()> {
    // Exclude atime: even a read-only scan can change it.
    let identity = |s: &Stat| {
        (
            s.st_dev,
            s.st_ino,
            s.st_nlink,
            s.st_size,
            s.st_mtime,
            s.st_mtime_nsec,
            s.st_ctime,
            s.st_ctime_nsec,
        )
    };
    if identity(before) != identity(after) {
        return Err(ErrorKind::InvalidData.into());
    }
    Ok(())
}

fn same_workspace(opened: &WorkspaceDirectory, reached: &WorkspaceDirectory) -> io::Result<()> {
    // Activity in another project can change directory timestamps.
    let opened = opened.metadata()?;
    let reached = reached.metadata()?;
    if (opened.st_dev, opened.st_ino) != (reached.st_dev, reached.st_ino) {
        return Err(ErrorKind::InvalidData.into());
    }
    Ok(())
}

struct InventoryDirectory(WorkspaceDirectory);

impl InventoryDirectory {
    fn check_manifest(&self, expected: &[u8]) -> io::Result<Stat> {
        let file = self.0.file(MANIFEST)?;
        let before = rustix::fs::fstat(&file)?;
        let mut bytes = Vec::new();
        Reader(&file)
            .take(expected.len() as u64 + 1)
            .read_to_end(&mut bytes)?;
        if bytes != expected {
            return Err(ErrorKind::InvalidData.into());
        }
        unchanged(&before, &self.0.stat(MANIFEST)?)?;
        Ok(before)
    }

    fn snapshot(
        &self,
        path: &str,
        sha256: &str,
        minimum: u64,
        copy: &mut impl Write,
    ) -> io::Result<()> {
        if let Some((name, child)) = path.split_once('/') {
            let dir = Self(self.0.child(name, WorkspaceMode::Existing)?);
            let before = dir.0.metadata()?;
            dir.snapshot(child, sha256, minimum, copy)?;
            return unchanged(&before, &self.0.stat(name)?);
        }
        self.snapshot_leaf(path, sha256, minimum, copy)
    }

    fn snapshot_leaf(
        &self,
        name: &str,
        sha256: &str,
        minimum: u64,
        copy: &mut impl Write,
    ) -> io::Result<()> {
        let before = self.0.stat(name)?;
        let size = byte_size(&before);
        if !inventory::hashable(size) {
            return Err(ErrorKind::InvalidData.into());
        }
        let (digest, quiet) = self.copy(name, &before, copy)?;
        if quiet < minimum || digest != sha256 {
            return Err(ErrorKind::InvalidData.into());
        }
        Ok(())
    }

    fn copy(&self, name: &str, before: &Stat, out: &mut impl Write) -> io::Result<(String, u64)> {
        let file = self.0.file(name)?;
        unchanged(before, &rustix::fs::fstat(&file)?)?;
        let quiet = inventory::quiet_seconds(file.metadata()?.modified()?);
        let size = byte_size(before);
        let digest = three_mf::copy_and_hash(&mut Reader(&file).take(size + 1), out, name, size)
            .map_err(|error| match error {
                three_mf::Error::Io(error) => error,
                _ => ErrorKind::InvalidData.into(),
            })?;
        unchanged(before, &rustix::fs::fstat(&file)?)?;
        unchanged(before, &self.0.stat(name)?)?;
        Ok((digest.to_string(), quiet))
    }
}

struct Scan<'a> {
    directory: &'a str,
    remaining: usize,
    files: Vec<Observed>,
}

impl Scan<'_> {
    fn visit(&mut self, dir: &InventoryDirectory, prefix: &str) -> io::Result<()> {
        for entry in dir.0.names()? {
            let entry = entry?;
            let name = entry.to_str().ok_or(ErrorKind::InvalidData)?;
            self.entry(dir, prefix, name)?;
        }
        Ok(())
    }

    fn entry(&mut self, dir: &InventoryDirectory, prefix: &str, name: &str) -> io::Result<()> {
        self.remaining = self
            .remaining
            .checked_sub(1)
            .ok_or(ErrorKind::InvalidData)?;
        let path = format!("{prefix}{name}");
        if inventory::ignored(&path) {
            return Ok(());
        }
        if !inventory::eligible(self.directory, &path) {
            return Err(ErrorKind::InvalidData.into());
        }
        let stat = dir.0.stat(name)?;
        if FileType::from_raw_mode(stat.st_mode) == FileType::Directory {
            let child = InventoryDirectory(dir.0.child(name, WorkspaceMode::Existing)?);
            unchanged(&stat, &child.0.metadata()?)?;
            let folder = format!("{path}/");
            self.visit(&child, &folder)?;
            self.files.push(Observed::pending(folder, 0));
            return unchanged(&stat, &dir.0.stat(name)?);
        }
        self.leaf(dir, name, path, stat)
    }

    fn leaf(
        &mut self,
        dir: &InventoryDirectory,
        name: &str,
        path: String,
        stat: Stat,
    ) -> io::Result<()> {
        let size = if read_only::is_single_file(&stat) {
            byte_size(&stat)
        } else {
            0
        };
        let mut file = Observed::pending(path, size);
        if inventory::hashable(size) {
            let (digest, quiet) = dir.copy(name, &stat, &mut io::sink())?;
            file.sha256 = Some(digest);
            file.quiet_seconds = quiet;
        }
        self.files.push(file);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::storage::filesystem::Filesystem;
    use crate::library::storage::run;
    use uuid::Uuid;

    async fn fixture() -> (tempfile::TempDir, LocalWorkspace) {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().canonicalize().unwrap();
        let filesystem = Filesystem::open(&path, Uuid::new_v4(), true).await.unwrap();
        (temp, filesystem.workspace())
    }

    #[tokio::test]
    async fn inspection_rechecks_the_fixed_workspace_after_reading() {
        use axum::http::StatusCode;
        const DIRECTORY: &str = "Projects/Desk bracket [a2bc1234abcd]";
        let (temp, workspace) = fixture().await;
        let path = temp.path().canonicalize().unwrap();
        let receipt = br#"{"project_id":"3670468d-10b1-443d-9ade-3829a18e3cdb","generation":1}"#;
        assert_eq!(
            verify_manifest(workspace.clone(), DIRECTORY, receipt)
                .await
                .unwrap_err()
                .0,
            StatusCode::CONFLICT
        );
        assert!(!path.join("Projects").exists());

        let project = path.join(DIRECTORY);
        std::fs::create_dir_all(&project).unwrap();
        std::fs::write(project.join(MANIFEST), receipt).unwrap();
        let live = path.join("Projects");
        let moved = path.join("moved");
        let stale = inspect(workspace.clone(), DIRECTORY, receipt, move |_, _| {
            std::fs::rename(&live, &moved)?;
            std::fs::create_dir(&live)?;
            std::fs::rename(moved.join(project.file_name().unwrap()), &project)
        })
        .await;
        assert_eq!(stale.unwrap_err().0, StatusCode::CONFLICT);
        verify_manifest(workspace, DIRECTORY, receipt)
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn a_storage_root_lost_during_inspection_is_unavailable_not_an_external_edit() {
        use axum::http::StatusCode;
        const DIRECTORY: &str = "Projects/Desk bracket [a2bc1234abcd]";
        let (temp, workspace) = fixture().await;
        let path = temp.path().canonicalize().unwrap();
        let project = path.join(DIRECTORY);
        let receipt = br#"{"project_id":"3670468d-10b1-443d-9ade-3829a18e3cdb","generation":1}"#;
        tokio::fs::create_dir_all(&project).await.unwrap();
        tokio::fs::write(project.join(MANIFEST), receipt)
            .await
            .unwrap();
        let marker = path.join(read_only::MARKER);
        let moved = marker.with_extension("offline");
        let lost = inspect(workspace.clone(), DIRECTORY, receipt, {
            let marker = marker.clone();
            let moved = moved.clone();
            move |_, _| std::fs::rename(marker, moved)
        })
        .await;
        assert_eq!(lost.unwrap_err().0, StatusCode::SERVICE_UNAVAILABLE);
        tokio::fs::rename(moved, marker).await.unwrap();
        verify_manifest(workspace, DIRECTORY, receipt)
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
        std::fs::write(temp.path().join("Projects").join(name), b"solid").unwrap();
        let mut scan = Scan {
            directory: "projects/bracket",
            remaining: inventory::ENTRIES,
            files: Vec::new(),
        };
        let refused = scan.visit(&dir, "").map_err(|error| error.kind());
        assert_eq!(refused, Err(ErrorKind::InvalidData));
        assert_eq!(scan.files.len(), 0);
    }
}
