use std::fs::File;
use std::io::{self, Write};
use std::path::PathBuf;

use rustix::fs::{self, AtFlags, Dir, Mode, OFlags, RenameFlags};
use uuid::Uuid;

use super::RegistryError;
use crate::{RootMarkerId, directory, open_verified_root};

pub(super) const MARKER: &str = ".prism3d-storage";

pub(super) async fn open(path: PathBuf, id: RootMarkerId) -> Result<File, RegistryError> {
    tokio::task::spawn_blocking(move || Ok(open_verified_root(&path, MARKER, id)?)).await?
}

pub(super) async fn initialize(path: PathBuf, id: RootMarkerId) -> Result<(), RegistryError> {
    tokio::task::spawn_blocking(move || {
        let dir = directory(&path).map_err(RegistryError::Unavailable)?;
        install_marker(&dir, id).map_err(|error| match error.kind() {
            io::ErrorKind::DirectoryNotEmpty | io::ErrorKind::AlreadyExists => {
                RegistryError::Conflict
            }
            _ => RegistryError::Unavailable(error),
        })?;
        // If deployment changed the configured path during initialization, don't
        // commit a binding to a marker that can no longer be reached there.
        open_verified_root(&path, MARKER, id)?;
        Ok(())
    })
    .await?
}

fn install_marker(dir: &File, id: RootMarkerId) -> io::Result<()> {
    require_empty(dir)?;
    publish_marker(dir, id)
}

fn publish_marker(dir: &File, id: RootMarkerId) -> io::Result<()> {
    let pending = format!(".prism3d-storage-pending-{}", Uuid::new_v4());
    let flags = OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let mut file = File::from(fs::openat(
        dir,
        pending.as_str(),
        flags,
        Mode::RUSR | Mode::WUSR,
    )?);
    let publish = (|| -> io::Result<()> {
        file.write_all(id.0.to_string().as_bytes())?;
        file.sync_all()?;
        fs::renameat_with(dir, pending.as_str(), dir, MARKER, RenameFlags::NOREPLACE)?;
        Ok(())
    })();
    if publish.is_err() {
        fs::unlinkat(dir, pending.as_str(), AtFlags::empty())?;
    }
    publish?;
    dir.sync_all()
}

fn require_empty(dir: &File) -> io::Result<()> {
    for entry in Dir::read_from(dir)? {
        if !matches!(entry?.file_name().to_bytes(), b"." | b"..") {
            return Err(io::ErrorKind::DirectoryNotEmpty.into());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_marker_created_after_the_empty_check_is_not_overwritten() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().canonicalize().unwrap();
        let dir = directory(&path).unwrap();
        let existing = RootMarkerId(Uuid::from_u128(1));
        require_empty(&dir).unwrap();
        publish_marker(&dir, existing).unwrap();

        let loser = RootMarkerId(Uuid::from_u128(2));
        let error = publish_marker(&dir, loser).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(crate::read_marker(&dir, MARKER).unwrap(), Some(existing));
        assert_eq!(path.read_dir().unwrap().count(), 1);
    }
}
