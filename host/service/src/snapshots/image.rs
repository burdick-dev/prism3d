//! Only the coordinator can invoke this participant, under its deployment
//! permit. Each admitted reader owns a verified copy independent of unlink.
mod store;

use std::fs::{self, File, OpenOptions};
use std::io::{Cursor, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use prism3d_contracts::snapshots_v1::*;
use prism3d_contracts::storage::objects_v1::{Content, OwnerId};
use sha2::{Digest, Sha256};
use tokio::sync::Mutex;
use uuid::Uuid;

use super::Participant;
use crate::HostPool;
use store::{Error, MAX_BYTES};

/// Trusted deployment configuration. The directory must already exist on
/// private durable local storage, outside every served or managed root.
pub struct HostImage {
    pub namespace: OwnerId,
    pub directory: PathBuf,
    pub requirements: Vec<ExternalRequirement>,
}

impl HostImage {
    pub(super) fn participant(self, pool: HostPool) -> Participant {
        let (issuer, access) = bind_scope();
        let owner = RegisteredOwner {
            module: Module::Host,
            namespace: self.namespace,
        };
        let port = Arc::new(Images {
            pool,
            owner,
            access,
            config: self,
            io: Arc::new(Mutex::new(())),
        });
        Participant {
            owner,
            issuer,
            port,
        }
    }

    fn path(&self, key: SnapshotKey) -> PathBuf {
        self.directory.join(format!(
            "{}-{}-{}.image",
            Uuid::from(key.history.installation),
            Uuid::from(key.history.timeline),
            Uuid::from(key.id)
        ))
    }
}

struct Images {
    pool: HostPool,
    owner: RegisteredOwner,
    access: ScopeAccess<OwnerScope>,
    config: HostImage,
    io: Arc<Mutex<()>>,
}

impl Images {
    fn admit(
        &self,
        grant: &Grant<OwnerScope>,
        key: SnapshotKey,
        action: OwnerAction,
    ) -> Result<(), SnapshotError> {
        self.access.authorize(
            grant,
            &OwnerScope {
                key,
                owner: self.owner.namespace,
                action,
            },
        )
    }

    // Carry the guard into the blocking worker: cancelling the awaiting task
    // must not allow a late create to run after a successful release.
    async fn file<T: Send + 'static>(
        &self,
        key: SnapshotKey,
        operation: impl FnOnce(&Path, File) -> Result<T, Error> + Send + 'static,
    ) -> Result<T, Error> {
        let guard = self.io.clone().lock_owned().await;
        let path = self.config.path(key);
        let root = self.config.directory.clone();
        tokio::task::spawn_blocking(move || {
            let _guard = guard;
            operation(&path, private_directory(&root)?)
        })
        .await?
    }
}

fn private_directory(path: &Path) -> Result<File, Error> {
    let metadata = path.symlink_metadata()?;
    if !metadata.is_dir() {
        return Err(Error::Unsupported);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if metadata.permissions().mode() & 0o077 != 0 {
            return Err(Error::Unsupported);
        }
    }
    Ok(File::open(path)?)
}

fn stage(path: &Path, root: File, id: Uuid, bytes: &[u8]) -> Result<Content, Error> {
    let mut options = OpenOptions::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.create_new(true).write(true).open(path)?;
    file.write_all(id.as_bytes())?;
    file.write_all(bytes)?;
    file.sync_all()?;
    root.sync_all()?;
    Ok(content(bytes))
}

fn verified(path: &Path, image: Image) -> Result<Vec<u8>, Error> {
    if !path.symlink_metadata()?.is_file() {
        return Err(Error::Unsupported);
    }
    let mut file = File::open(path)?;
    let mut id = [0; 16];
    file.read_exact(&mut id)?;
    if Uuid::from_bytes(id) != Uuid::from(image.id) {
        return Err(Error::Unsupported);
    }
    let mut bytes = Vec::new();
    file.take(MAX_BYTES as u64 + 1).read_to_end(&mut bytes)?;
    if content(&bytes) != image.content {
        return Err(Error::Unsupported);
    }
    Ok(bytes)
}

fn content(bytes: &[u8]) -> Content {
    Content {
        bytes: bytes.len() as u64,
        sha256: Sha256::digest(bytes).into(),
    }
}

impl SnapshotOwner for Images {
    fn capture<'a>(
        &'a self,
        grant: &'a Grant<OwnerScope>,
        key: SnapshotKey,
    ) -> Operation<'a, OwnerCapture> {
        Box::pin(async move {
            self.admit(grant, key, OwnerAction::Capture)?;
            let (format, schema_version, bytes) =
                store::export(&self.pool).await.map_err(Error::export)?;
            let id = Uuid::new_v4();
            let content = self
                .file(key, move |path, root| stage(path, root, id, &bytes))
                .await
                .map_err(Error::export)?;
            let image = Image {
                id: id.into(),
                owner_version: OwnerVersion(1),
                schema_version,
                format,
                content,
            };
            Ok(OwnerCapture {
                key,
                image: OwnerImage {
                    owner: self.owner,
                    image,
                },
                objects: Vec::new(),
                requirements: self.config.requirements.clone(),
            })
        })
    }

    fn open_image<'a>(
        &'a self,
        grant: &'a Grant<OwnerScope>,
        key: SnapshotKey,
        image: OwnerImage,
    ) -> Operation<'a, Box<dyn SnapshotBytes>> {
        Box::pin(async move {
            self.admit(grant, key, OwnerAction::Open(image))?;
            let bytes = self
                .file(key, move |path, _root| verified(path, image.image))
                .await
                .map_err(|error| {
                    tracing::warn!(%error, "cannot verify staged Host image");
                    SnapshotError::Unverified
                })?;
            Ok(Box::new(Copy(Cursor::new(bytes))) as Box<dyn SnapshotBytes>)
        })
    }

    fn release<'a>(&'a self, grant: &'a Grant<OwnerScope>, key: SnapshotKey) -> Operation<'a, ()> {
        Box::pin(async move {
            self.admit(grant, key, OwnerAction::Release)?;
            self.file(key, |path, root| {
                // The Host journal already committed Releasing. An interrupted
                // capture may not have created a file; sync even on retry.
                match fs::remove_file(path) {
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => (),
                    result => result?,
                }
                root.sync_all()?;
                Ok(())
            })
            .await
            .map_err(|error| {
                tracing::warn!(%error, "cannot confirm Host image release");
                SnapshotError::Uncertain
            })
        })
    }
}

struct Copy(Cursor<Vec<u8>>);

impl SnapshotBytes for Copy {
    fn read<'a>(&'a mut self, buffer: &'a mut [u8]) -> Operation<'a, usize> {
        Box::pin(async move { self.0.read(buffer).map_err(|_io| SnapshotError::Unverified) })
    }
}
