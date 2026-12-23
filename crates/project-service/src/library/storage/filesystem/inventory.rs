use std::fs::File;
use std::io::{self, ErrorKind, Read, Seek, Write};

use rustix::fs::{self, AtFlags, Dir, FileType, Mode, Stat};

use super::{ApiError, Filesystem, Root, directory_flags};
use crate::library::storage::{Observed, inventory, publication::MANIFEST, read_only};
use crate::library::worker::Reader;
use crate::three_mf;

impl Filesystem {
    pub(in crate::library::storage) async fn verify_manifest(
        &self,
        directory: &str,
        expected: &[u8],
    ) -> Result<(), ApiError> {
        self.inspect(directory, expected, |_, _| Ok(())).await
    }

    pub(in crate::library::storage) async fn scan_working(
        &self,
        directory: &str,
        expected: &[u8],
    ) -> Result<Vec<Observed>, ApiError> {
        self.inspect(directory, expected, |project, directory| {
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
        &self,
        directory: &str,
        path: &str,
        sha256: &str,
        expected: &[u8],
        minimum: u64,
    ) -> Result<File, ApiError> {
        let (path, sha256) = (path.to_owned(), sha256.to_owned());
        self.inspect(directory, expected, move |project, _| {
            let mut copy = tempfile::tempfile()?;
            project.snapshot(&path, &sha256, minimum, &mut copy)?;
            copy.rewind()?;
            Ok(copy)
        })
        .await
    }

    async fn inspect<T: Send + 'static>(
        &self,
        directory: &str,
        expected: &[u8],
        read: impl FnOnce(&Root, &str) -> io::Result<T> + Send + 'static,
    ) -> Result<T, ApiError> {
        let (path, id) = (self.path.clone(), self.id);
        let (directory, expected) = (directory.to_owned(), expected.to_owned());
        self.with_root("inspect working directory", move |root| {
            let inspect = || {
                let project = root.descend(&directory)?;
                let before = fs::fstat(&project.0)?;
                let manifest = project.check_manifest(&expected)?;
                let result = read(&project, &directory)?;
                // The open project may no longer be reachable by its old name.
                let root = Root::open(&path)?;
                root.verify(id)?;
                let current = root.descend(&directory)?;
                unchanged(&before, &fs::fstat(&current.0)?)?;
                unchanged(&manifest, &current.check_manifest(&expected)?)?;
                Ok(result)
            };
            Ok(inspect())
        })
        .await?
        .map_err(read_error)
    }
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

impl Root {
    fn descend(&self, path: &str) -> io::Result<Self> {
        let mut dir = self.0.try_clone()?;
        for name in path.split('/') {
            dir = fs::openat(&dir, name, directory_flags(), Mode::empty())?.into();
        }
        Ok(Self(dir))
    }

    fn stat(&self, name: &str) -> io::Result<Stat> {
        Ok(fs::statat(&self.0, name, AtFlags::SYMLINK_NOFOLLOW)?)
    }

    fn check_manifest(&self, expected: &[u8]) -> io::Result<Stat> {
        let file = self.file(MANIFEST)?;
        let before = fs::fstat(&file)?;
        let mut bytes = Vec::new();
        file.take(expected.len() as u64 + 1)
            .read_to_end(&mut bytes)?;
        if bytes != expected {
            return Err(ErrorKind::InvalidData.into());
        }
        unchanged(&before, &self.stat(MANIFEST)?)?;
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
            let dir = self.descend(name)?;
            let before = fs::fstat(&dir.0)?;
            dir.snapshot(child, sha256, minimum, copy)?;
            return unchanged(&before, &self.stat(name)?);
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
        let before = self.stat(name)?;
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
        let file = self.file(name)?;
        unchanged(before, &fs::fstat(&file)?)?;
        let quiet = inventory::quiet_seconds(file.metadata()?.modified()?);
        let size = byte_size(before);
        let digest = three_mf::copy_and_hash(&mut Reader(&file).take(size + 1), out, name, size)
            .map_err(|error| match error {
                three_mf::Error::Io(error) => error,
                _ => ErrorKind::InvalidData.into(),
            })?;
        unchanged(before, &fs::fstat(&file)?)?;
        unchanged(before, &self.stat(name)?)?;
        Ok((digest.to_string(), quiet))
    }
}

struct Scan<'a> {
    directory: &'a str,
    remaining: usize,
    files: Vec<Observed>,
}

impl Scan<'_> {
    fn visit(&mut self, dir: &Root, prefix: &str) -> io::Result<()> {
        for entry in Dir::read_from(&dir.0)? {
            let entry = entry?;
            let name = entry
                .file_name()
                .to_str()
                .map_err(|error| io::Error::new(ErrorKind::InvalidData, error))?;
            if !matches!(name, "." | "..") {
                self.entry(dir, prefix, name)?;
            }
        }
        Ok(())
    }

    fn entry(&mut self, dir: &Root, prefix: &str, name: &str) -> io::Result<()> {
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
        let stat = dir.stat(name)?;
        if FileType::from_raw_mode(stat.st_mode) == FileType::Directory {
            let child = dir.descend(name)?;
            unchanged(&stat, &fs::fstat(&child.0)?)?;
            let folder = format!("{path}/");
            self.visit(&child, &folder)?;
            self.files.push(Observed::pending(folder, 0));
            return unchanged(&stat, &dir.stat(name)?);
        }
        self.leaf(dir, name, path, stat)
    }

    fn leaf(&mut self, dir: &Root, name: &str, path: String, stat: Stat) -> io::Result<()> {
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
    use crate::library::storage::run;

    fn model_directory() -> io::Result<tempfile::TempDir> {
        let dir = tempfile::tempdir()?;
        std::fs::write(dir.path().join("model.step"), [1; 4096])?;
        Ok(dir)
    }

    #[tokio::test]
    async fn cancelled_scan_stops_hashing_and_releases_its_worker() {
        static WORKERS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);
        let (started, ready) = tokio::sync::oneshot::channel();
        let (release, stalled) = std::sync::mpsc::channel();
        let (finished, result) = tokio::sync::oneshot::channel();
        let scan = tokio::spawn(run(&WORKERS, "scan", move || {
            let dir = model_directory()?;
            let root = Root::open(&dir.path().canonicalize()?)?;
            let before = root.stat("model.step")?;
            started.send(()).unwrap();
            stalled.recv().unwrap();
            let mut output = Vec::new();
            let read = root.copy("model.step", &before, &mut output);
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
    #[test]
    fn a_name_that_is_not_utf8_fails_the_scan_instead_of_being_skipped_or_renamed() {
        use std::os::unix::ffi::OsStrExt;
        let dir = tempfile::tempdir().unwrap();
        let name = std::ffi::OsStr::from_bytes(b"caf\xe9.stl");
        std::fs::write(dir.path().join(name), b"solid").unwrap();
        let root = Root::open(&dir.path().canonicalize().unwrap()).unwrap();
        let mut scan = Scan {
            directory: "projects/bracket",
            remaining: inventory::ENTRIES,
            files: Vec::new(),
        };
        let refused = scan.visit(&root, "").map_err(|error| error.kind());
        assert_eq!(refused, Err(ErrorKind::InvalidData));
        assert_eq!(scan.files.len(), 0);
    }
}
