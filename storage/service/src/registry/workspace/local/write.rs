use std::fs::File;
use std::io::{self, Read};
use std::os::unix::fs::MetadataExt;

use rustix::fs::{self, AtFlags, Mode, OFlags, RenameFlags};
use rustix::io::Errno;
use uuid::Uuid;

use super::{WorkspaceDirectory, check_name, regular_file};

/// Prefix of a private staging entry, followed by a random UUID.
pub const PENDING_FILE_PREFIX: &str = ".pending-";

impl WorkspaceDirectory {
    /// Publish a fully written file; false means another creator won the race.
    ///
    /// # Errors
    ///
    /// Refuses invalid names and returns staging or filesystem errors.
    pub fn publish_new(
        &self,
        name: &str,
        write: impl FnOnce(&mut File) -> io::Result<()>,
    ) -> io::Result<bool> {
        atomic_write(&self.0, name, None, write)
    }

    /// Replace one existing single-link file after rechecking its entry.
    ///
    /// The caller must already hold the directory writer lock, and decides
    /// whether the existing file's bytes authorize a replacement.
    ///
    /// # Errors
    ///
    /// Refuses a changed entry or invalid name, and returns staging or I/O errors.
    pub fn replace(
        &self,
        name: &str,
        previous: &File,
        write: impl FnOnce(&mut File) -> io::Result<()>,
    ) -> io::Result<()> {
        atomic_write(&self.0, name, Some(previous), write).map(drop)
    }
}

/// Create a new complete file in a directory the caller already owns.
///
/// This does not resolve any registered root. It shares atomic publication
/// with the native workspace for the standalone adapter's private blobs.
///
/// # Errors
///
/// Refuses invalid names and returns source or filesystem errors.
pub fn publish_new_file(dir: &File, name: &str, mut data: impl Read) -> io::Result<bool> {
    atomic_write(dir, name, None, |out| io::copy(&mut data, out).map(drop))
}

fn atomic_write(
    dir: &File,
    name: &str,
    replacing: Option<&File>,
    write: impl FnOnce(&mut File) -> io::Result<()>,
) -> io::Result<bool> {
    check_name(name)?;
    let temp = format!("{PENDING_FILE_PREFIX}{}", Uuid::new_v4());
    let flags = OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::CLOEXEC | OFlags::NOFOLLOW;
    let mut file = File::from(fs::openat(dir, &temp, flags, Mode::RUSR | Mode::WUSR)?);
    let result = (|| {
        write(&mut file)?;
        file.sync_all()?;
        check_entry(dir, &temp, &file)?;
        if let Some(previous) = replacing {
            check_entry(dir, name, previous)?;
            fs::renameat(dir, &temp, dir, name)?;
            return Ok(true);
        }
        match fs::renameat_with(dir, &temp, dir, name, RenameFlags::NOREPLACE) {
            Ok(()) => Ok(true),
            Err(Errno::EXIST) => Ok(false),
            Err(error) => Err(error.into()),
        }
    })();
    if matches!(result, Ok(true)) {
        dir.sync_all()?;
    } else {
        fs::unlinkat(dir, &temp, AtFlags::empty())?;
    }
    result
}

fn check_entry(dir: &File, name: &str, expected: &File) -> io::Result<()> {
    let found = regular_file(dir, name.as_ref())?.metadata()?;
    let expected = expected.metadata()?;
    if (found.dev(), found.ino()) != (expected.dev(), expected.ino()) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(())
}
