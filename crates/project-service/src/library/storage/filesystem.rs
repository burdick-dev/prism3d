//! A flat, dedicated directory. The marker and blobs are siblings so a single
//! open directory pins the verified mount for the duration of each operation.

use std::fs::File;
use std::io::{self, BufRead, BufReader, Read};
use std::path::{Component, Path, PathBuf};

use flate2::bufread::GzDecoder;
use rustix::fs::{self, AtFlags, Dir, Mode, OFlags, RenameFlags};
use sha2::{Digest, Sha256};
use tempfile::TempDir;
use tokio::sync::Semaphore;
use uuid::Uuid;

use super::read_only::regular_file;
use super::{ApiError, BlobKey, Limits, Manifest, spool_limit};

const MARKER: &str = ".prism3d-projects";

fn directory_flags() -> OFlags {
    OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC
}

#[derive(Clone)]
pub(in crate::library) struct Filesystem {
    path: PathBuf,
    id: Uuid,
}

impl Filesystem {
    pub(super) async fn id(path: &Path) -> Result<Uuid, ApiError> {
        let path = path.to_owned();
        blocking("identify storage root", move || {
            Ok(Root::open(&path)?.marker()?.unwrap_or_else(Uuid::new_v4))
        })
        .await
    }

    pub(super) async fn open(path: &Path, id: Uuid, initialize: bool) -> Result<Self, ApiError> {
        let path = path.to_owned();
        blocking("verify storage root", move || {
            let root = Root::open(&path)?;
            if initialize && root.marker()?.is_none() {
                root.require_empty()?;
                root.publish(MARKER, id.to_string().as_bytes())?;
            }
            root.verify(id)?;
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
        blocking(operation, move || {
            let root = Root::open(&path)?;
            root.verify(id)?;
            job(root)
        })
        .await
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

    pub(super) async fn put(
        &self,
        files: impl Iterator<Item = (BlobKey, PathBuf)>,
    ) -> Result<(), ApiError> {
        let files: Vec<_> = files.collect();
        self.with_root("store parts", move |root| {
            let limits = Limits::default();
            let mut budget = VerificationBudget {
                compressed: spool_limit(limits),
                expanded: limits.expanded_bytes,
            };
            for (key, path) in files {
                root.store(key, &path, &mut budget)?;
            }
            Ok(())
        })
        .await
    }

    pub(super) async fn fetch(
        &self,
        manifest: &Manifest,
        limits: Limits,
    ) -> Result<TempDir, ApiError> {
        let keys: Vec<_> = manifest.blob_keys().collect();
        self.with_root("fetch parts", move |root| {
            let directory = tempfile::tempdir()?;
            let spool = File::from(fs::open(
                directory.path(),
                directory_flags(),
                Mode::empty(),
            )?);
            let mut remaining = spool_limit(limits);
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
        let mut gzip = GzDecoder::new(BufReader::new(file.take(size + 1)));
        let mut hash = Sha256::new();
        let bytes = io::copy(&mut gzip.by_ref().take(self.expanded + 1), &mut hash)?;
        self.expanded = self.expanded.checked_sub(bytes).ok_or(invalid)?;
        if !gzip.into_inner().fill_buf()?.is_empty() || hash.finalize()[..] != key.bytes() {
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

async fn blocking<T: Send + 'static>(
    operation: &'static str,
    job: impl FnOnce() -> io::Result<T> + Send + 'static,
) -> Result<T, ApiError> {
    static WORKERS: Semaphore = Semaphore::const_new(16);
    run(&WORKERS, operation, job).await
}

async fn run<T: Send + 'static>(
    workers: &'static Semaphore,
    operation: &'static str,
    job: impl FnOnce() -> io::Result<T> + Send + 'static,
) -> Result<T, ApiError> {
    let permit = workers
        .try_acquire()
        .map_err(|_| ApiError::storage(operation))?;
    tokio::task::spawn_blocking(move || {
        // A timed-out request cannot cancel a worker stuck on a mounted drive.
        let _permit = permit;
        job()
    })
    .await
    .map_err(|_| ApiError::internal(operation))?
    .map_err(|_| ApiError::storage(operation))
}

struct Root(File);

impl Root {
    fn open(path: &Path) -> io::Result<Self> {
        let mut components = path.components();
        if components.next() != Some(Component::RootDir) || path.parent().is_none() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        // NOFOLLOW only protects the last component of each openat.
        let flags = directory_flags();
        let mut dir = fs::open("/", flags, Mode::empty())?;
        for component in components {
            let Component::Normal(name) = component else {
                return Err(io::ErrorKind::InvalidInput.into());
            };
            dir = fs::openat(dir, name, flags, Mode::empty())?;
        }
        Ok(Self(dir.into()))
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
                if self.publish(&name, open_spooled(path)?)? {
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
        if io::copy(&mut source.take(size + 1), &mut output)? != size {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(size)
    }

    fn marker(&self) -> io::Result<Option<Uuid>> {
        let file = match self.file(MARKER) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error),
        };
        let mut bytes = Vec::new();
        file.take(37).read_to_end(&mut bytes)?;
        if bytes.len() != 36 {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Uuid::try_parse_ascii(&bytes)
            .map(Some)
            .map_err(|_| io::ErrorKind::InvalidData.into())
    }

    fn verify(&self, id: Uuid) -> io::Result<()> {
        if self.marker()? != Some(id) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(())
    }

    /// Publish only a complete file, returning false if another writer won.
    fn publish(&self, name: &str, mut data: impl Read) -> io::Result<bool> {
        let temp = format!(".pending-{}", Uuid::new_v4());
        let flags = OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::CLOEXEC;
        let mut file = File::from(fs::openat(&self.0, &temp, flags, Mode::RUSR | Mode::WUSR)?);
        let written = io::copy(&mut data, &mut file).and_then(|_| file.sync_all());
        let result = written.and_then(|()| {
            match fs::renameat_with(&self.0, &temp, &self.0, name, RenameFlags::NOREPLACE) {
                Ok(()) => Ok(true),
                Err(rustix::io::Errno::EXIST) => Ok(false),
                Err(error) => Err(error.into()),
            }
        });
        if matches!(result, Ok(true)) {
            self.0.sync_all()?;
        } else {
            fs::unlinkat(&self.0, &temp, AtFlags::empty())?;
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use std::io::{self, Read};

    use super::{Root, VerificationBudget};

    #[test]
    fn a_root_read_accepts_a_leaf_but_not_a_nested_path() {
        let dir = tempfile::tempdir().unwrap();
        let root = Root::open(&dir.path().canonicalize().unwrap()).unwrap();
        std::fs::create_dir(dir.path().join("folder")).unwrap();
        std::fs::write(dir.path().join("folder/item"), b"nested").unwrap();
        assert!(root.file("folder/item").is_err());
    }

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
        static WORKERS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);
        let (started, ready) = tokio::sync::oneshot::channel();
        let (release, stalled) = std::sync::mpsc::channel();
        let probe = tokio::spawn(super::run(&WORKERS, "probe", move || {
            started.send(()).unwrap();
            let _ = stalled.recv();
            Ok(())
        }));
        ready.await.unwrap();
        probe.abort();
        assert!(matches!(probe.await, Err(err) if err.is_cancelled()));
        assert!(super::run(&WORKERS, "extra", || Ok(())).await.is_err());
        release.send(()).unwrap();
        drop(WORKERS.acquire().await.unwrap());
        assert!(super::run(&WORKERS, "retry", || Ok(())).await.is_ok());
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
