use std::ffi::OsStr;
use std::fs::File;
use std::io;
use std::os::fd::AsFd;
use std::os::unix::ffi::OsStrExt;
use std::path::{Component, Path};

use rustix::fs::{self, AtFlags, FileType, Mode, OFlags};

pub(in crate::library) const MARKER: &str = ".prism3d-projects";

pub(super) fn directory_flags() -> OFlags {
    OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC
}

pub(in crate::library) fn directory(path: &Path) -> io::Result<File> {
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
    Ok(dir.into())
}

fn leaf_name(name: &OsStr) -> io::Result<&OsStr> {
    let leaf = name.as_bytes();
    if matches!(leaf, b"" | b"." | b"..") || leaf.iter().any(|b| matches!(b, b'/' | b'\\' | 0)) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok(name)
}

pub(super) fn is_single_file(stat: &fs::Stat) -> bool {
    FileType::from_raw_mode(stat.st_mode) == FileType::RegularFile && stat.st_nlink == 1
}

/// Only a single direct child may be opened relative to the pinned directory.
/// NOFOLLOW alone would still allow a symlink in an intermediate component.
pub(in crate::library) fn regular_file(dir: impl AsFd, name: &OsStr) -> io::Result<File> {
    let name = leaf_name(name)?;
    // Never knowingly open a device. Keep the descriptor checks too: an
    // external editor can replace a directory entry between statat and openat.
    let stat = fs::statat(&dir, name, AtFlags::SYMLINK_NOFOLLOW)?;
    if !is_single_file(&stat) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    // NONBLOCK keeps an unexpected FIFO from hanging the worker.
    let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
    let file = File::from(fs::openat(dir, name, flags, Mode::empty())?);
    if !is_single_file(&fs::fstat(&file)?) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(file)
}
