use std::fs::File;
use std::io::{self, ErrorKind, Read, Seek, Write};

use rustix::fs::{self, AtFlags, Dir, FileType, Mode, Stat};

use super::{ApiError, Filesystem, Root, directory_flags};
use crate::library::storage::{Observed, inventory, publication::MANIFEST, read_only};
use crate::three_mf;

impl Filesystem {
    pub(in crate::library::storage) async fn scan_working(
        &self,
        directory: &str,
        expected: &[u8],
    ) -> Result<Vec<Observed>, ApiError> {
        self.inspect(directory, expected, |project, directory| {
            let mut scan = Scan {
                directory,
                remaining: inventory::ENTRIES,
                bytes: inventory::HASH_BUDGET,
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
        let size = before.st_size as u64;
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
        let size = before.st_size as u64;
        let digest = three_mf::copy_and_hash(&mut (&file).take(size + 1), out, name, size)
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
    bytes: u64,
    files: Vec<Observed>,
}

impl Scan<'_> {
    fn visit(&mut self, dir: &Root, prefix: &str) -> io::Result<()> {
        for entry in Dir::read_from(&dir.0)? {
            let entry = entry?;
            let name = entry
                .file_name()
                .to_str()
                .map_err(|_| ErrorKind::InvalidData)?;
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
            stat.st_size as u64
        } else {
            0
        };
        let mut file = Observed::pending(path, size);
        if inventory::hashable(size) {
            self.bytes = self.bytes.checked_sub(size).ok_or(ErrorKind::InvalidData)?;
            let (digest, quiet) = dir.copy(name, &stat, &mut io::sink())?;
            file.sha256 = Some(digest);
            file.quiet_seconds = quiet;
        }
        self.files.push(file);
        Ok(())
    }
}
