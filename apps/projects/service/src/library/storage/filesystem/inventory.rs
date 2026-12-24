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
mod tests;
