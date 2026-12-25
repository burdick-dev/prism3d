use std::fs::{File, Metadata};
use std::io::{self, Read};
use std::os::unix::fs::MetadataExt;

use digest_io::IoWrapper;
use prism3d_contracts::storage::objects_v1::{ByteStream, ObjectId, Operation, StorageError};
use rustix::fs::{self, AtFlags, Mode, OFlags, StatVfsMountFlags};
use rustix::io::Errno;
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;
use uuid::Uuid;

use super::uncertain;
use crate::registry::capacity::HEADROOM;
use crate::regular_file;

mod removal;
pub(super) use removal::Removal;

const CHUNK: usize = 16 * 1024;

pub(super) type Stamp = [u8; 32];

pub(super) enum Stage {
    Complete(Stamp),
    Discarded(StorageError),
}

pub(super) struct Evidence {
    pub sha256: [u8; 32],
    pub stamp: Stamp,
}

pub(super) fn capacity(dir: &File) -> Result<u64, StorageError> {
    Ok(free_bytes(dir)?.saturating_sub(HEADROOM))
}

pub(in crate::registry) fn free_bytes(dir: &File) -> Result<u64, StorageError> {
    let stat = fs::fstatvfs(dir).map_err(io_error)?;
    if stat.f_flag.contains(StatVfsMountFlags::RDONLY) || stat.f_frsize == 0 {
        return Err(StorageError::Unavailable);
    }
    stat.f_bavail
        .checked_mul(stat.f_frsize)
        .ok_or(StorageError::Unavailable)
}

pub(super) async fn stage(
    root: File,
    object: ObjectId,
    size: u64,
    source: &mut dyn ByteStream,
) -> Result<Stage, StorageError> {
    let leaf = name(object);
    let (root, leaf, file) = blocking(move || {
        let flags =
            OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC;
        // A collision is not our attempt. Never open, adopt or unlink it.
        let file =
            fs::openat(&root, leaf.as_str(), flags, Mode::RUSR | Mode::WUSR).map_err(uncertain)?;
        Ok((root, leaf, File::from(file)))
    })
    .await?;
    let mut file = tokio::fs::File::from_std(file);
    let result = match copy(size, source, &mut file).await {
        Ok(()) => file.flush().await.map_err(io_error),
        Err(error) => Err(error),
    };
    // Wait for Tokio's last blocking write before either fsync or cleanup.
    let file = file.into_std().await;
    blocking(move || match result {
        Ok(()) => {
            file.sync_all().map_err(uncertain)?;
            root.sync_all().map_err(uncertain)?;
            Ok(Stage::Complete(linked_stamp(&root, &leaf, &file)?))
        }
        Err(error) => {
            // Discard only this attempt, not an unexpected entry at its name.
            linked_stamp(&root, &leaf, &file)?;
            fs::unlinkat(&root, leaf.as_str(), AtFlags::empty()).map_err(uncertain)?;
            root.sync_all().map_err(uncertain)?;
            Ok(Stage::Discarded(error))
        }
    })
    .await
}

pub(super) trait StageSink: Send {
    fn append<'a>(&'a mut self, bytes: &'a [u8]) -> Operation<'a, ()>;
}

impl StageSink for tokio::fs::File {
    fn append<'a>(&'a mut self, bytes: &'a [u8]) -> Operation<'a, ()> {
        Box::pin(async move { self.write_all(bytes).await.map_err(io_error) })
    }
}

pub(super) async fn copy(
    mut remaining: u64,
    source: &mut dyn ByteStream,
    output: &mut dyn StageSink,
) -> Result<(), StorageError> {
    let mut chunk = vec![0; CHUNK];
    loop {
        // A one-byte EOF probe cannot exceed the on-disk reservation.
        let limit = usize::try_from(remaining).unwrap_or(CHUNK);
        let buffer = &mut chunk[..limit.clamp(1, CHUNK)];
        let count = source.read(buffer).await?;
        if count == 0 {
            if remaining != 0 {
                return Err(StorageError::Unverified);
            }
            return Ok(());
        }
        let data = buffer.get(..count).ok_or(StorageError::Unverified)?;
        remaining = remaining
            .checked_sub(count as u64) // The validated chunk fits on all supported targets.
            .ok_or(StorageError::Unverified)?;
        output.append(data).await?;
    }
}

pub(super) async fn verify(
    root: File,
    object: ObjectId,
    size: u64,
) -> Result<Evidence, StorageError> {
    blocking(move || {
        let leaf = name(object);
        let (file, before) = pinned(&root, &leaf)?;
        let sha256 = digest(&file, size)?;
        let after = linked_stamp(&root, &leaf, &file)?;
        if before != after {
            return Err(StorageError::Uncertain);
        }
        Ok(Evidence {
            sha256,
            stamp: after,
        })
    })
    .await
}

pub(super) fn digest(file: &File, size: u64) -> Result<[u8; 32], StorageError> {
    let mut sha256 = IoWrapper(Sha256::new());
    let count = io::copy(&mut file.take(size.saturating_add(1)), &mut sha256).map_err(io_error)?;
    if count != size {
        return Err(StorageError::Unverified);
    }
    Ok(sha256.0.finalize().into())
}

fn name(object: ObjectId) -> String {
    format!(".prism3d-stage-{}", Uuid::from(object))
}

// The descriptor owns the shared lock, including while a blocking read
// outlives its stream. An exclusive holder may have unlinked the candidate
// between open and lock, so verify the directory entry after acquiring it.
fn pinned(root: &File, leaf: &str) -> Result<(File, Stamp), StorageError> {
    let file = regular_file(root, leaf.as_ref()).map_err(uncertain)?;
    file.try_lock_shared().map_err(lock_error)?;
    let stamp = linked_stamp(root, leaf, &file)?;
    Ok((file, stamp))
}

fn lock_error(error: std::fs::TryLockError) -> StorageError {
    tracing::warn!(%error, "cannot lock local Storage candidate");
    StorageError::Unavailable
}

pub(super) fn candidate(
    root: &File,
    object: ObjectId,
    size: u64,
    expected: Stamp,
) -> Result<File, StorageError> {
    let (file, _) = pinned(root, &name(object))?;
    confirm(&file, size, expected)?;
    Ok(file)
}

pub(super) fn confirm(file: &File, size: u64, expected: Stamp) -> Result<(), StorageError> {
    let metadata = file.metadata().map_err(uncertain)?;
    if metadata.len() != size {
        return Err(StorageError::Unverified);
    }
    if stamp(&metadata) != expected {
        return Err(StorageError::Uncertain);
    }
    Ok(())
}

fn linked_stamp(root: &File, leaf: &str, file: &File) -> Result<Stamp, StorageError> {
    let found = regular_file(root, leaf.as_ref()).map_err(uncertain)?;
    let expected = stamp(&file.metadata().map_err(uncertain)?);
    if stamp(&found.metadata().map_err(uncertain)?) != expected {
        return Err(StorageError::Uncertain);
    }
    Ok(expected)
}

// A conservative local check, not a proof against a privileged editor or a
// cloned filesystem. If the mount changes these attributes, fail closed.
pub(super) fn stamp(metadata: &Metadata) -> Stamp {
    let mut evidence = [0; 32];
    for (out, field) in evidence.as_chunks_mut::<8>().0.iter_mut().zip([
        metadata.dev().to_be_bytes(),
        metadata.ino().to_be_bytes(),
        metadata.ctime().to_be_bytes(),
        metadata.ctime_nsec().to_be_bytes(),
    ]) {
        out.copy_from_slice(&field);
    }
    evidence
}

pub(in crate::registry) async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, StorageError> + Send + 'static,
) -> Result<T, StorageError> {
    tokio::task::spawn_blocking(work).await.map_err(uncertain)?
}

fn io_error(error: impl Into<io::Error>) -> StorageError {
    let error = error.into();
    tracing::warn!(%error, "local write I/O failed");
    if matches!(
        Errno::from_io_error(&error),
        Some(Errno::NOSPC | Errno::DQUOT)
    ) {
        StorageError::Capacity
    } else {
        StorageError::Unavailable
    }
}

#[cfg(test)]
mod tests {
    use prism3d_contracts::storage::objects_v1::Operation;

    use super::*;

    struct NeverRead;

    impl ByteStream for NeverRead {
        fn read<'a>(&'a mut self, _: &'a mut [u8]) -> Operation<'a, usize> {
            panic!("a collision must not consume the source");
        }
    }

    #[tokio::test]
    async fn an_existing_candidate_is_never_adopted_or_replaced() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().canonicalize().unwrap();
        let object = Uuid::new_v4().into();
        let candidate = path.join(name(object));
        tokio::fs::write(&candidate, b"previous attempt")
            .await
            .unwrap();

        let root = crate::directory(&path).unwrap();
        assert!(matches!(
            stage(root, object, 0, &mut NeverRead).await,
            Err(StorageError::Uncertain)
        ));
        assert_eq!(
            tokio::fs::read(candidate).await.unwrap(),
            b"previous attempt"
        );
    }

    #[test]
    fn disk_pressure_is_distinct_from_an_unavailable_filesystem() {
        assert_eq!(io_error(Errno::NOSPC), StorageError::Capacity);
        assert_eq!(io_error(Errno::DQUOT), StorageError::Capacity);
        assert_eq!(io_error(Errno::IO), StorageError::Unavailable);
    }
}
