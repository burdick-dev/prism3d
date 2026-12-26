//! A staged image can include inline videos. Stream to disk, not a Vec per
//! reader. Only a verified, private copy is admitted to the external tool.
use std::fs::File;
use std::io::{self, Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use prism3d_contracts::snapshots_v1::{
    Image, Module, Operation, SnapshotBytes, SnapshotError, SnapshotKey,
};
use prism3d_contracts::storage::objects_v1::Content;
#[cfg(unix)]
use rustix::fs::{self, AtFlags, Mode, OFlags};
use sha2::{Digest, Sha256};
use tokio::io::AsyncReadExt;
use tokio::sync::OwnedMutexGuard;
use uuid::Uuid;

use super::Images;

#[cfg(test)]
mod tests;

// Retain Host v1's bound. The other owners can contain inline media; bound
// disk use per image independently of the smaller in-memory copy buffer.
const HOST_LIMIT: u64 = 64 * 1024 * 1024;
const MEDIA_LIMIT: u64 = 64 * 1024 * 1024 * 1024;

/// Keep the lease in blocking workers too. Cancelling the awaiting caller
/// cannot let release finish ahead of a late create, backup or rename.
#[derive(Clone)]
pub(super) struct Files {
    _lease: Arc<OwnedMutexGuard<()>>,
    root: PathBuf,
    path: PathBuf,
    pub scratch: PathBuf,
    pub limit: u64,
}

impl Images {
    pub(super) async fn files(&self, key: SnapshotKey) -> Files {
        // Preserve the original Host path and image envelope across upgrades.
        let point = format!(
            "{}-{}-{}",
            Uuid::from(key.history.installation),
            Uuid::from(key.history.timeline),
            Uuid::from(key.id)
        );
        let (name, limit) = if self.owner.module == Module::Host {
            (point, HOST_LIMIT)
        } else {
            (
                format!("{point}-{}", Uuid::from(self.owner.namespace)),
                MEDIA_LIMIT,
            )
        };
        let root = self.config.directory.clone();
        let path = root.join(format!("{name}.image"));
        Files {
            _lease: Arc::new(self.io.clone().lock_owned().await),
            root,
            scratch: path.with_extension("partial"),
            path,
            limit,
        }
    }
}

impl Files {
    async fn run<T: Send + 'static>(
        &self,
        failure: SnapshotError,
        operation: impl FnOnce(&Self, File) -> io::Result<T> + Send + 'static,
    ) -> Result<T, SnapshotError> {
        let files = self.clone();
        tokio::task::spawn_blocking(move || {
            let root = private_directory(&files.root)?;
            operation(&files, root)
        })
        .await
        .map_err(|error| {
            tracing::warn!(%error, "snapshot file worker stopped");
            failure
        })?
        .map_err(|error| {
            tracing::warn!(kind = ?error.kind(), "snapshot files unavailable");
            failure
        })
    }

    pub async fn start(&self) -> Result<File, SnapshotError> {
        self.run(SnapshotError::ExportFailed, |files, root| {
            match read(&root, &files.path) {
                Err(error) if error.kind() == io::ErrorKind::NotFound => {
                    create(&root, &files.scratch)
                }
                _ => Err(io::ErrorKind::AlreadyExists.into()),
            }
        })
        .await
    }

    pub async fn seal(&self, id: Uuid) -> Result<Content, SnapshotError> {
        self.run(SnapshotError::ExportFailed, move |files, root| {
            let mut image = create(&root, &files.path)?;
            image.write_all(id.as_bytes())?;
            let content = copy(read(&root, &files.scratch)?, &mut image, files.limit)?;
            image.sync_all()?;
            unlink(&root, &files.scratch)?;
            root.sync_all()?;
            Ok(content)
        })
        .await
    }

    pub async fn open(&self, image: Image) -> Result<Box<dyn SnapshotBytes>, SnapshotError> {
        let file = self
            .run(SnapshotError::Unverified, move |files, root| {
                let mut file = read(&root, &files.path)?;
                if file.metadata()?.len().checked_sub(16) != Some(image.content.bytes) {
                    return Err(io::ErrorKind::InvalidData.into());
                }
                let mut id = [0; 16];
                file.read_exact(&mut id)?;
                if Uuid::from_bytes(id) != Uuid::from(image.id) {
                    return Err(io::ErrorKind::InvalidData.into());
                }
                let mut private = anonymous(&root)?;
                if copy(file, &mut private, files.limit)? != image.content {
                    return Err(io::ErrorKind::InvalidData.into());
                }
                private.rewind()?;
                Ok(private)
            })
            .await?;
        Ok(Box::new(Reader(tokio::fs::File::from_std(file))))
    }

    pub async fn release(&self) -> Result<(), SnapshotError> {
        self.run(SnapshotError::Uncertain, |files, root| {
            // Host has durably fenced release. An interrupted capture can
            // leave either file (or neither); still sync the directory.
            unlink(&root, &files.scratch)?;
            unlink(&root, &files.path)?;
            root.sync_all()
        })
        .await
    }
}

// Only generated UUID leaves are resolved relative to the checked handle.
#[cfg(unix)]
fn leaf(path: &Path) -> io::Result<&std::ffi::OsStr> {
    path.file_name()
        .ok_or_else(|| io::ErrorKind::InvalidInput.into())
}

#[cfg(unix)]
fn unlink(root: &File, path: &Path) -> io::Result<()> {
    match fs::unlinkat(root, leaf(path)?, AtFlags::empty()) {
        Ok(()) | Err(rustix::io::Errno::NOENT) => Ok(()),
        Err(error) => Err(error.into()),
    }
}

#[cfg(unix)]
fn private_directory(path: &Path) -> io::Result<File> {
    use std::os::unix::fs::PermissionsExt;
    use std::path::Component;

    // The root comes from deployment configuration, never the handoff.
    // NOFOLLOW only protects the final component, so pin each one in turn.
    let mut parts = path.components();
    if parts.next() != Some(Component::RootDir) || path.parent().is_none() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let mut dir = fs::open("/", flags, Mode::empty())?;
    for component in parts {
        let Component::Normal(name) = component else {
            return Err(io::ErrorKind::InvalidInput.into());
        };
        dir = fs::openat(dir, name, flags, Mode::empty())?;
    }
    let root = File::from(dir);
    if root.metadata()?.permissions().mode() & 0o077 != 0 {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    Ok(root)
}

#[cfg(unix)]
fn create(root: &File, path: &Path) -> io::Result<File> {
    exclusive(root, path, OFlags::WRONLY)
}

#[cfg(unix)]
fn exclusive(root: &File, path: &Path, access: OFlags) -> io::Result<File> {
    let flags = access | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    Ok(fs::openat(root, leaf(path)?, flags, Mode::RUSR | Mode::WUSR)?.into())
}

#[cfg(unix)]
fn anonymous(root: &File) -> io::Result<File> {
    // Remove the name before writing any data. A caller admitted before
    // release can keep reading this descriptor, but the copy has no path.
    let name = PathBuf::from(format!("{}.reader", Uuid::new_v4()));
    let file = exclusive(root, &name, OFlags::RDWR)?;
    fs::unlinkat(root, &name, AtFlags::empty())?;
    Ok(file)
}

#[cfg(unix)]
fn read(root: &File, path: &Path) -> io::Result<File> {
    use std::os::unix::fs::MetadataExt;

    let name = leaf(path)?;
    let stat = fs::statat(root, name, AtFlags::SYMLINK_NOFOLLOW)?;
    if fs::FileType::from_raw_mode(stat.st_mode) != fs::FileType::RegularFile {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
    let file = File::from(fs::openat(root, name, flags, Mode::empty())?);
    let metadata = file.metadata()?;
    if !metadata.is_file() || metadata.nlink() != 1 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(file)
}

// Do not stage data on platforms without the private directory primitives.
#[cfg(not(unix))]
use unsupported::{anonymous, create, private_directory, read, unlink};
#[cfg(not(unix))]
mod unsupported {
    use super::*;

    pub(super) fn private_directory(_: &Path) -> io::Result<File> {
        Err(io::ErrorKind::Unsupported.into())
    }

    pub(super) fn read(_: &File, _: &Path) -> io::Result<File> {
        Err(io::ErrorKind::Unsupported.into())
    }

    pub(super) use read as create;

    pub(super) fn anonymous(_: &File) -> io::Result<File> {
        Err(io::ErrorKind::Unsupported.into())
    }

    pub(super) fn unlink(_: &File, _: &Path) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }
}

fn copy(mut from: File, to: &mut File, limit: u64) -> io::Result<Content> {
    let mut hash = Sha256::new();
    let mut buffer = [0; 64 * 1024];
    let mut bytes = 0;
    loop {
        let n = from.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        bytes += n as u64;
        if bytes > limit {
            return Err(io::ErrorKind::FileTooLarge.into());
        }
        hash.update(&buffer[..n]);
        to.write_all(&buffer[..n])?;
    }
    Ok(Content {
        bytes,
        sha256: hash.finalize().into(),
    })
}

struct Reader(tokio::fs::File);

impl SnapshotBytes for Reader {
    fn read<'a>(&'a mut self, buffer: &'a mut [u8]) -> Operation<'a, usize> {
        Box::pin(async move {
            if buffer.is_empty() {
                return Err(SnapshotError::Conflict);
            }
            self.0.read(buffer).await.map_err(|error| {
                tracing::warn!(kind = ?error.kind(), "snapshot read failed");
                SnapshotError::Unverified
            })
        })
    }
}
