use std::fs::File;
use std::io::{self, Read, Write};
use std::os::unix::fs::MetadataExt;

use digest_io::IoWrapper;
use rustix::fs::{self, AtFlags, Mode, OFlags, RenameFlags};
use rustix::io::Errno;
use sha2::{Digest, Sha256};
use uuid::Uuid;

use super::{ApiError, Filesystem, Reader, Root, directory_flags};
use crate::library::storage::publication::{MANIFEST_LIMIT, ProjectManifest, WorkingFile};

/// Followed by a new ID while a file is being written.
pub(super) const PENDING: &str = ".pending-";

impl Filesystem {
    pub(in crate::library::storage) async fn publish_working(
        &self,
        working: WorkingFile,
    ) -> Result<bool, ApiError> {
        self.with_root("publish working file", move |root| {
            root.publish_in(&working.path, |dir, name| {
                dir.store_working(name, working.file, working.size, working.sha256)
            })
        })
        .await
    }

    pub(in crate::library::storage) async fn publish_manifest(
        &self,
        manifest: ProjectManifest,
    ) -> Result<bool, ApiError> {
        self.with_root("publish project manifest", move |root| {
            root.publish_in(&manifest.path, |dir, name| {
                dir.store_manifest(name, &manifest)
            })
        })
        .await
    }
}

impl Root {
    fn publish_in(
        self,
        path: &str,
        write: impl FnOnce(Self, &str) -> io::Result<bool>,
    ) -> io::Result<bool> {
        // Resolve collisions only beneath the verified root. An invalid mount
        // marker must still be reported as a storage failure by with_root.
        let result = self.parent(path).and_then(|(dir, name)| write(dir, name));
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
        &self,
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
        let existing = match self.existing(name)? {
            Some(file) => file,
            None if self.atomic_write(name, None, create)? => return Ok(true),
            None => self.file(name)?, // A concurrent creator won the rename.
        };
        matches_working_copy(existing, size, sha256)
    }

    fn store_manifest(&self, name: &str, manifest: &ProjectManifest) -> io::Result<bool> {
        // Lock the stable directory, not the file being replaced. Another
        // worker can outlive its request (and the database transaction).
        self.0.try_lock()?;
        let existing = self.existing(name)?;
        if let Some(file) = &existing {
            let mut bytes = Vec::new();
            file.take(MANIFEST_LIMIT as u64 + 1)
                .read_to_end(&mut bytes)?;
            if bytes == manifest.bytes {
                return Ok(true);
            }
            if !manifest.can_replace(&bytes) {
                return Ok(false);
            }
        }
        self.atomic_write(name, existing.as_ref(), |out| {
            out.write_all(&manifest.bytes)
        })
    }

    // Paths have passed the common publication checks. Resolve one component
    // per openat even when mkdirat lost a race to another creator.
    fn parent(mut self, path: &str) -> io::Result<(Self, &str)> {
        let (parent, name) = path.rsplit_once('/').ok_or(io::ErrorKind::InvalidInput)?;
        for component in parent.split('/') {
            match fs::mkdirat(&self.0, component, Mode::RWXU) {
                Ok(()) => self.0.sync_all()?,
                Err(Errno::EXIST) => (),
                Err(error) => return Err(error.into()),
            }
            self.0 = fs::openat(&self.0, component, directory_flags(), Mode::empty())?.into();
        }
        Ok((self, name))
    }

    fn existing(&self, name: &str) -> io::Result<Option<File>> {
        match self.file(name) {
            Ok(file) => Ok(Some(file)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error),
        }
    }

    /// Publish only a complete file, returning false if another writer won.
    pub(super) fn publish(&self, name: &str, mut data: impl Read) -> io::Result<bool> {
        self.atomic_write(name, None, |out| io::copy(&mut data, out).map(|_| ()))
    }

    fn atomic_write(
        &self,
        name: &str,
        replacing: Option<&File>,
        write: impl FnOnce(&mut File) -> io::Result<()>,
    ) -> io::Result<bool> {
        let temp = format!("{PENDING}{}", Uuid::new_v4());
        let flags =
            OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::CLOEXEC | OFlags::NOFOLLOW;
        let mut file = File::from(fs::openat(&self.0, &temp, flags, Mode::RUSR | Mode::WUSR)?);
        let result = (|| {
            write(&mut file)?;
            file.sync_all()?;
            self.check_entry(&temp, &file)?;
            if let Some(previous) = replacing {
                self.check_entry(name, previous)?;
                fs::renameat(&self.0, &temp, &self.0, name)?;
                return Ok(true);
            }
            match fs::renameat_with(&self.0, &temp, &self.0, name, RenameFlags::NOREPLACE) {
                Ok(()) => Ok(true),
                Err(Errno::EXIST) => Ok(false),
                Err(error) => Err(error.into()),
            }
        })();
        if matches!(result, Ok(true)) {
            self.0.sync_all()?;
        } else {
            fs::unlinkat(&self.0, &temp, AtFlags::empty())?;
        }
        result
    }

    fn check_entry(&self, name: &str, expected: &File) -> io::Result<()> {
        let found = self.file(name)?.metadata()?;
        let expected = expected.metadata()?;
        if (found.dev(), found.ino()) != (expected.dev(), expected.ino()) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(())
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
