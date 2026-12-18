use std::ffi::OsStr;
use std::fs::File;
use std::io;
use std::os::fd::AsFd;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;

use rustix::fs::{self, Mode, OFlags};

fn leaf_name(name: &OsStr) -> io::Result<&OsStr> {
    let leaf = name.as_bytes();
    if matches!(leaf, b"" | b"." | b"..") || leaf.iter().any(|b| matches!(b, b'/' | b'\\' | 0)) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok(name)
}

/// Only a single direct child may be opened relative to the pinned directory.
/// NOFOLLOW alone would still allow a symlink in an intermediate component.
pub(super) fn regular_file(dir: impl AsFd, name: &OsStr) -> io::Result<File> {
    // NONBLOCK keeps an unexpected FIFO from hanging the worker.
    let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
    let file = File::from(fs::openat(dir, leaf_name(name)?, flags, Mode::empty())?);
    let metadata = file.metadata()?;
    if !metadata.is_file() || metadata.nlink() != 1 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(file)
}
