//! The marker, blobs and Projects directory are siblings so a single
//! open directory pins the verified mount for the duration of each operation.

mod cleanup;
mod inventory;
mod publication;

use std::fs::File;
use std::io::{self, BufRead, BufReader, Read};
use std::path::{Path, PathBuf};

use digest_io::IoWrapper;
use flate2::bufread::GzDecoder;
use prism3d_storage::registry::{LocalWorkspace, publish_new_file};
use prism3d_storage::{
    RootMarkerId, copy_exact_file, open_verified_root, read_marker, verify_marker,
};
use rustix::fs::{self, AtFlags, Dir, Mode, OFlags};
use sha2::{Digest, Sha256};
use tempfile::TempDir;
use uuid::Uuid;

use super::read_only::{MARKER, directory, directory_flags, regular_file};
use super::{ApiError, BlobKey, Limits, blocking, spool_limit};
use crate::library::worker::Reader;

pub(super) use inventory::{scan_working, snapshot_working, verify_manifest};
pub(super) use publication::{publish_manifest, publish_working};

#[derive(Clone)]
pub(in crate::library) struct Filesystem {
    path: PathBuf,
    id: Uuid,
}

impl Filesystem {
    pub(super) async fn id(path: &Path) -> Result<Uuid, ApiError> {
        let path = path.to_owned();
        blocking("identify storage root", move || {
            let root = Root::open(&path)?;
            Ok(read_marker(&root.0, MARKER)?.map_or_else(Uuid::new_v4, |marker| marker.0))
        })
        .await
    }

    pub(super) async fn open(path: &Path, id: Uuid, initialize: bool) -> Result<Self, ApiError> {
        let path = path.to_owned();
        blocking("verify storage root", move || {
            if initialize {
                Root::open(&path)?.initialize(id)?;
            } else {
                Root::verified(&path, id)?;
            }
            Ok(Self { path, id })
        })
        .await
    }

    async fn with_root<T: Send + 'static>(
        &self,
        operation: &'static str,
        job: impl FnOnce(Root) -> io::Result<T> + Send + 'static,
    ) -> Result<T, ApiError> {
        let Self { path, id } = self.clone();
        blocking(operation, move || job(Root::verified(&path, id)?)).await
    }

    pub(super) async fn available(&self) -> bool {
        self.with_root("test storage root", |root| {
            let name = format!(".probe-{}", Uuid::new_v4());
            if !root.publish(&name, &b"test"[..])? {
                return Err(io::ErrorKind::AlreadyExists.into());
            }
            fs::unlinkat(&root.0, name, AtFlags::empty())?;
            Ok(())
        })
        .await
        .is_ok()
    }

    pub(super) fn workspace(&self) -> LocalWorkspace {
        LocalWorkspace::standalone(self.path.clone(), RootMarkerId(self.id))
    }

    pub(super) async fn put(
        &self,
        files: impl Iterator<Item = (BlobKey, PathBuf)>,
    ) -> Result<(), ApiError> {
        let limits = Limits::default();
        let budget = VerificationBudget {
            compressed: spool_limit(limits),
            expanded: limits.expanded_bytes,
        };
        self.put_bounded(files, budget).await
    }

    pub(super) async fn put_original(
        &self,
        key: BlobKey,
        path: PathBuf,
        size: u64,
    ) -> Result<(), ApiError> {
        let budget = VerificationBudget {
            compressed: super::compressed_limit(size, 1),
            expanded: size,
        };
        self.put_bounded(std::iter::once((key, path)), budget).await
    }

    async fn put_bounded(
        &self,
        files: impl Iterator<Item = (BlobKey, PathBuf)>,
        mut budget: VerificationBudget,
    ) -> Result<(), ApiError> {
        let files: Vec<_> = files.collect();
        self.with_root("store parts", move |root| {
            for (key, path) in files {
                root.store(key, &path, &mut budget)?;
            }
            Ok(())
        })
        .await
    }

    pub(super) async fn fetch(
        &self,
        keys: impl Iterator<Item = BlobKey>,
        mut remaining: u64,
    ) -> Result<TempDir, ApiError> {
        let keys: Vec<_> = keys.collect();
        self.with_root("fetch parts", move |root| {
            let directory = tempfile::tempdir()?;
            let spool = File::from(fs::open(
                directory.path(),
                directory_flags(),
                Mode::empty(),
            )?);
            for key in keys {
                remaining -= root.fetch_part(key, &spool, remaining)?;
            }
            Ok(directory)
        })
        .await
    }

    pub(super) async fn read_small_part(
        &self,
        key: BlobKey,
        maximum: u64,
    ) -> Result<Option<Vec<u8>>, ApiError> {
        self.with_root("read preview part", move |root| {
            let file = root.file(&key.to_string())?;
            let size = file.metadata()?.len();
            if size > maximum {
                return Ok(None);
            }
            read_preview(file, size, size + 1).map(Some)
        })
        .await
    }

    pub(super) async fn read_part_prefix(
        &self,
        key: BlobKey,
        maximum: u64,
    ) -> Result<Vec<u8>, ApiError> {
        self.with_root("read part prefix", move |root| {
            let file = root.file(&key.to_string())?;
            let size = file.metadata()?.len().min(maximum);
            read_preview(file, size, size)
        })
        .await
    }
}

struct VerificationBudget {
    compressed: u64,
    expanded: u64,
}

impl VerificationBudget {
    // The staged key hashes uncompressed bytes. Different gzip encodings of
    // the same part are interchangeable; an invalid trailer or extra member isn't.
    fn verify(&mut self, file: File, key: BlobKey) -> io::Result<()> {
        let invalid = io::ErrorKind::InvalidData;
        let size = file.metadata()?.len();
        self.compressed = self.compressed.checked_sub(size).ok_or(invalid)?;
        let mut gzip = GzDecoder::new(BufReader::new(Reader(file).take(size + 1)));
        let mut hash = IoWrapper(Sha256::new());
        let bytes = io::copy(&mut Reader(&mut gzip).take(self.expanded + 1), &mut hash)?;
        self.expanded = self.expanded.checked_sub(bytes).ok_or(invalid)?;
        if !gzip.into_inner().fill_buf()?.is_empty() || hash.0.finalize()[..] != key.bytes() {
            return Err(invalid.into());
        }
        Ok(())
    }
}

fn read_preview(file: File, size: u64, limit: u64) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    file.take(limit).read_to_end(&mut bytes)?;
    if bytes.len() as u64 != size {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(bytes)
}

/// Staged and fetched parts live in a service-created temporary directory.
/// Trust the OS temp base, but not a replacement for the spool or file.
pub(super) fn open_spooled(path: &Path) -> io::Result<File> {
    let parent = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    let name = path.file_name().ok_or(io::ErrorKind::InvalidInput)?;
    let dir = fs::open(parent, directory_flags(), Mode::empty())?;
    regular_file(dir, name)
}

fn workspace_relative(path: &str) -> io::Result<&str> {
    path.strip_prefix("Projects/")
        .ok_or_else(|| io::ErrorKind::InvalidInput.into())
}

struct Root(File);

impl Root {
    fn open(path: &Path) -> io::Result<Self> {
        directory(path).map(Self)
    }

    fn verified(path: &Path, id: Uuid) -> io::Result<Self> {
        Ok(Self(open_verified_root(path, MARKER, RootMarkerId(id))?))
    }

    fn publish(&self, name: &str, data: impl Read) -> io::Result<bool> {
        publish_new_file(&self.0, name, data)
    }

    fn initialize(&self, id: Uuid) -> io::Result<()> {
        if read_marker(&self.0, MARKER)?.is_none() {
            self.require_empty()?;
            self.publish(MARKER, id.to_string().as_bytes())?;
        }
        verify_marker(&self.0, MARKER, RootMarkerId(id)).map_err(Into::into)
    }

    fn require_empty(&self) -> io::Result<()> {
        for entry in Dir::read_from(&self.0)? {
            if !matches!(entry?.file_name().to_bytes(), b"." | b"..") {
                return Err(io::ErrorKind::DirectoryNotEmpty.into());
            }
        }
        Ok(())
    }

    fn file(&self, name: &str) -> io::Result<File> {
        regular_file(&self.0, name.as_ref())
    }

    fn store(&self, key: BlobKey, path: &Path, budget: &mut VerificationBudget) -> io::Result<()> {
        let name = key.to_string();
        let existing = match self.file(&name) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                if self.publish(&name, Reader(open_spooled(path)?))? {
                    return Ok(());
                }
                // Verify the concurrent winner just like any existing blob.
                self.file(&name)?
            }
            Err(error) => return Err(error),
        };
        budget.verify(existing, key)
    }

    fn fetch_part(&self, key: BlobKey, spool: &File, remaining: u64) -> io::Result<u64> {
        let name = key.to_string();
        let source = self.file(&name)?;
        let size = source.metadata()?.len();
        if size > remaining {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let flags =
            OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::CLOEXEC | OFlags::NOFOLLOW;
        let mut output = File::from(fs::openat(spool, name, flags, Mode::RUSR | Mode::WUSR)?);
        copy_exact_file(Reader(source), &mut output, size)?;
        Ok(size)
    }
}

#[cfg(test)]
mod tests {
    use std::io::{self, Read};

    use super::{Root, VerificationBudget};

    #[test]
    fn reuse_checks_both_limits_across_the_package() {
        let staged = super::super::tests::package();
        let part = &staged.manifest().parts()[0];
        let open = || staged.open_blob(part.digest()).unwrap();
        let size = open().metadata().unwrap().len();
        for (compressed, expanded) in [(size, part.size() * 2), (size * 2, part.size())] {
            let mut budget = VerificationBudget {
                compressed,
                expanded,
            };
            budget.verify(open(), part.digest()).unwrap();
            assert!(budget.verify(open(), part.digest()).is_err());
        }
    }

    #[tokio::test]
    async fn a_cancelled_probe_keeps_its_slot_until_the_blocking_worker_exits() {
        use crate::library::storage::run;
        static WORKERS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);
        let (started, ready) = tokio::sync::oneshot::channel();
        let (release, stalled) = std::sync::mpsc::channel();
        let probe = tokio::spawn(run(&WORKERS, "probe", move || {
            started.send(()).unwrap();
            let _ = stalled.recv();
            Ok(())
        }));
        ready.await.unwrap();
        probe.abort();
        assert!(matches!(probe.await, Err(err) if err.is_cancelled()));
        assert!(run(&WORKERS, "extra", || Ok(())).await.is_err());
        release.send(()).unwrap();
        drop(WORKERS.acquire().await.unwrap());
        assert!(run(&WORKERS, "retry", || Ok(())).await.is_ok());
    }

    #[test]
    fn interrupted_and_losing_writers_leave_only_the_complete_winner() {
        struct InterruptedSource;

        impl Read for InterruptedSource {
            fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
                // Even this error is a failure unless the final rename returned it.
                Err(io::ErrorKind::AlreadyExists.into())
            }
        }

        let dir = tempfile::tempdir().unwrap();
        let root = Root::open(&dir.path().canonicalize().unwrap()).unwrap();
        let name = "a".repeat(64);
        let partial = b"partial".as_slice().chain(InterruptedSource);
        assert!(root.publish(&name, partial).is_err());
        assert_eq!(dir.path().read_dir().unwrap().count(), 0);
        assert!(root.publish(&name, b"complete".as_slice()).unwrap());
        assert!(!root.publish(&name, b"replacement".as_slice()).unwrap());
        assert_eq!(std::fs::read(dir.path().join(name)).unwrap(), b"complete");
        assert_eq!(dir.path().read_dir().unwrap().count(), 1);
    }
}
