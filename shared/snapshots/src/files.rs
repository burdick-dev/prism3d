//! A staged image can include inline videos. Stream to disk, not a Vec per
//! reader. Only a verified, private copy is admitted to the external tool.
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use prism3d_contracts::snapshots_v1::{
    Image, Module, Operation, SnapshotBytes, SnapshotError, SnapshotKey,
};
use prism3d_contracts::storage::objects_v1::Content;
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

    pub async fn start(&self) -> Result<(), SnapshotError> {
        self.run(SnapshotError::ExportFailed, |files, _| {
            if files.path.try_exists()? {
                return Err(io::ErrorKind::AlreadyExists.into());
            }
            create(&files.scratch).map(drop)
        })
        .await
    }

    pub async fn seal(&self, id: Uuid) -> Result<Content, SnapshotError> {
        self.run(SnapshotError::ExportFailed, move |files, root| {
            let mut image = create(&files.path)?;
            image.write_all(id.as_bytes())?;
            let content = copy(File::open(&files.scratch)?, &mut image, files.limit)?;
            image.sync_all()?;
            fs::remove_file(&files.scratch)?;
            root.sync_all()?;
            Ok(content)
        })
        .await
    }

    pub async fn open(&self, image: Image) -> Result<Box<dyn SnapshotBytes>, SnapshotError> {
        let file = self
            .run(SnapshotError::Unverified, move |files, _| {
                let metadata = files.path.symlink_metadata()?;
                if !metadata.is_file()
                    || metadata.len().checked_sub(16) != Some(image.content.bytes)
                {
                    return Err(io::ErrorKind::InvalidData.into());
                }
                let mut file = File::open(&files.path)?;
                let mut id = [0; 16];
                file.read_exact(&mut id)?;
                if Uuid::from_bytes(id) != Uuid::from(image.id) {
                    return Err(io::ErrorKind::InvalidData.into());
                }
                let mut private = tempfile::tempfile_in(&files.root)?;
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
            unlink(&files.scratch)?;
            unlink(&files.path)?;
            root.sync_all()
        })
        .await
    }
}

fn unlink(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}

fn private_directory(path: &Path) -> io::Result<File> {
    let metadata = path.symlink_metadata()?;
    if !metadata.is_dir() {
        return Err(io::ErrorKind::NotADirectory.into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if metadata.permissions().mode() & 0o077 != 0 {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
    }
    File::open(path)
}

fn create(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.create_new(true).write(true).open(path)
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
