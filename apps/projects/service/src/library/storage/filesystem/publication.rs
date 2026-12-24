use std::fs::File;
use std::io::{self, Read, Write};

use digest_io::IoWrapper;
use prism3d_storage::registry::{
    LocalWorkspace, OpenWorkspaceError, WorkspaceDirectory, WorkspaceMode,
};
use rustix::io::Errno;
use sha2::{Digest, Sha256};

use super::{ApiError, Reader, blocking, workspace_relative};
use crate::library::storage::publication::{MANIFEST_LIMIT, ProjectManifest, WorkingFile};

pub(in crate::library::storage) async fn publish_working(
    workspace: LocalWorkspace,
    working: WorkingFile,
) -> Result<bool, ApiError> {
    blocking("publish working file", move || {
        publish_in(&workspace, &working.path, |dir, name| {
            store_working(&dir, name, working.file, working.size, working.sha256)
        })
    })
    .await
}

pub(in crate::library::storage) async fn publish_manifest(
    workspace: LocalWorkspace,
    manifest: ProjectManifest,
) -> Result<bool, ApiError> {
    blocking("publish project manifest", move || {
        publish_in(&workspace, &manifest.path, |dir, name| {
            store_manifest(&dir, name, &manifest)
        })
    })
    .await
}

fn publish_in(
    workspace: &LocalWorkspace,
    path: &str,
    write: impl FnOnce(WorkspaceDirectory, &str) -> io::Result<bool>,
) -> io::Result<bool> {
    let relative = workspace_relative(path)?;
    // A wrong marker is a storage failure, not a working-file conflict.
    let workspace = match workspace.open(WorkspaceMode::Create) {
        Ok(directory) => directory,
        Err(OpenWorkspaceError::Root(error)) => return Err(error.into()),
        Err(OpenWorkspaceError::Directory(error)) => return collision(Err(error)),
    };
    collision(parent(workspace, relative).and_then(|(dir, name)| write(dir, name)))
}

fn collision(result: io::Result<bool>) -> io::Result<bool> {
    match result {
        Err(error)
            if error.kind() == io::ErrorKind::InvalidData
                || matches!(
                    Errno::from_io_error(&error),
                    Some(Errno::LOOP | Errno::NOTDIR | Errno::ISDIR)
                ) =>
        {
            Ok(false)
        }
        other => other,
    }
}

fn store_working(
    dir: &WorkspaceDirectory,
    name: &str,
    file: File,
    size: u64,
    sha256: [u8; 32],
) -> io::Result<bool> {
    let create = |out: &mut File| {
        if io::copy(&mut Reader(file).take(size + 1), out)? != size {
            return Err(io::Error::other("working file length changed"));
        }
        Ok(())
    };
    let existing = match existing(dir, name)? {
        Some(file) => file,
        None if dir.publish_new(name, create)? => return Ok(true),
        None => dir.file(name)?, // A concurrent creator won the rename.
    };
    matches_working_copy(existing, size, sha256)
}

fn store_manifest(
    dir: &WorkspaceDirectory,
    name: &str,
    manifest: &ProjectManifest,
) -> io::Result<bool> {
    // Lock the stable directory, not the file being replaced. Another worker
    // can outlive its request (and the database transaction).
    dir.try_lock()?;
    let write = |out: &mut File| out.write_all(&manifest.bytes);
    let Some(file) = existing(dir, name)? else {
        return dir.publish_new(name, write);
    };
    let mut bytes = Vec::new();
    Reader(&file)
        .take(MANIFEST_LIMIT as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes == manifest.bytes {
        return Ok(true);
    }
    if !manifest.can_replace(&bytes) {
        return Ok(false);
    }
    dir.replace(name, &file, write)?;
    Ok(true)
}

fn parent(mut dir: WorkspaceDirectory, path: &str) -> io::Result<(WorkspaceDirectory, &str)> {
    let (parent, name) = path.rsplit_once('/').ok_or(io::ErrorKind::InvalidInput)?;
    for component in parent.split('/') {
        dir = dir.child(component, WorkspaceMode::Create)?;
    }
    Ok((dir, name))
}

fn existing(dir: &WorkspaceDirectory, name: &str) -> io::Result<Option<File>> {
    match dir.file(name) {
        Ok(file) => Ok(Some(file)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

fn matches_working_copy(existing: File, size: u64, sha256: [u8; 32]) -> io::Result<bool> {
    if existing.metadata()?.len() != size {
        return Ok(false);
    }
    let mut hash = IoWrapper(Sha256::new());
    let count = io::copy(&mut Reader(existing).take(size + 1), &mut hash)?;
    Ok(count == size && hash.0.finalize()[..] == sha256)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::storage::filesystem::Filesystem;
    use uuid::Uuid;

    #[tokio::test]
    async fn a_writer_does_not_reopen_a_replaced_workspace_by_name() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().canonicalize().unwrap();
        let filesystem = Filesystem::open(&path, Uuid::new_v4(), true).await.unwrap();
        let live = path.join("Projects");
        let moved = path.join("moved");
        let project = "Desk bracket [a2bc1234abcd]";
        let working = format!("Projects/{project}/part.step");

        let accepted = publish_in(&filesystem.workspace(), &working, |dir, name| {
            std::fs::rename(&live, &moved)?;
            std::fs::create_dir_all(live.join(project))?;
            dir.publish_new(name, |out| out.write_all(b"complete"))
        });

        assert!(accepted.unwrap());
        assert_eq!(
            std::fs::read(moved.join(project).join("part.step")).unwrap(),
            b"complete"
        );
        assert_eq!(std::fs::read_dir(live.join(project)).unwrap().count(), 0);
    }
}
