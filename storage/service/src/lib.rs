//! Managed local storage: a location registry and descriptor-relative filesystem reads.
//!
//! The caller supplies a trusted binding and leaf name from its own metadata.
//! These primitives do not authorize access, select an object version, or
//! guarantee that a writer cannot mutate an open file in place.

#![cfg(any(target_os = "linux", target_os = "macos"))]

#[cfg(feature = "registry")]
pub mod registry;
#[cfg(feature = "registry")]
pub(crate) mod s3;

use std::ffi::OsStr;
use std::fs::File;
use std::io::{self, Read, Write};
use std::os::fd::AsFd;
use std::os::unix::ffi::OsStrExt;
use std::path::{Component, Path};

use rustix::fs::{self, AtFlags, FileType, Mode, OFlags};
use uuid::Uuid;

/// Identity stored on a root, distinct from a registry's location ID.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RootMarkerId(pub Uuid);

/// Failure before a file lookup can take place at a verified destination.
#[derive(Debug, thiserror::Error)]
pub enum OpenRootError {
    /// The directory could not be reached or its marker could not be read.
    #[error("storage root unavailable")]
    Unavailable(#[source] io::Error),
    /// The directory was reached but its marker did not establish identity.
    #[error("storage root identity not verified")]
    WrongRoot(#[source] io::Error),
}

impl From<OpenRootError> for io::Error {
    fn from(error: OpenRootError) -> Self {
        match error {
            OpenRootError::Unavailable(cause) | OpenRootError::WrongRoot(cause) => cause,
        }
    }
}

/// Open and verify a root without initializing it or following a fallback.
///
/// Use the returned descriptor for the operation, not the original path.
///
/// # Errors
///
/// Returns [`OpenRootError::Unavailable`] if the directory or marker cannot be
/// checked and [`OpenRootError::WrongRoot`] for an absent, invalid or different
/// marker at a reached directory.
pub fn open_verified_root(
    path: &Path,
    marker: &str,
    expected: RootMarkerId,
) -> Result<File, OpenRootError> {
    let dir = directory(path).map_err(OpenRootError::Unavailable)?;
    verify_marker(&dir, marker, expected)?;
    Ok(dir)
}

/// Verify a marker on a directory that is already open.
///
/// # Errors
///
/// Reports the same marker failures as [`open_verified_root`].
pub fn verify_marker(
    dir: &File,
    marker: &str,
    expected: RootMarkerId,
) -> Result<(), OpenRootError> {
    use io::ErrorKind::InvalidData;

    match read_marker(dir, marker) {
        Ok(Some(found)) if found == expected => Ok(()),
        Ok(_) => Err(OpenRootError::WrongRoot(InvalidData.into())),
        Err(error) if error.kind() == InvalidData => Err(OpenRootError::WrongRoot(error)),
        Err(error) => Err(OpenRootError::Unavailable(error)),
    }
}

/// Read a UUID marker without treating malformed markers as absent.
///
/// # Errors
///
/// Returns an I/O error for a marker that cannot be safely opened or decoded.
pub fn read_marker(dir: &File, marker: &str) -> io::Result<Option<RootMarkerId>> {
    let file = match regular_file(dir, marker.as_ref()) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    // A hyphenated UUID is exactly 36 ASCII bytes. Read one more to detect growth.
    let mut bytes = Vec::new();
    file.take(37).read_to_end(&mut bytes)?;
    if bytes.len() != 36 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Uuid::try_parse_ascii(&bytes)
        .map(|id| Some(RootMarkerId(id)))
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
}

/// Flags for pinning one directory component without following a symlink.
pub fn directory_flags() -> OFlags {
    OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC
}

/// Open an absolute directory other than `/` without following any symlink.
///
/// # Errors
///
/// Rejects non-absolute paths, parent traversal and paths that cannot be opened.
pub fn directory(path: &Path) -> io::Result<File> {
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

/// Check whether an entry is a regular file with exactly one hard link.
pub fn is_single_file(stat: &fs::Stat) -> bool {
    FileType::from_raw_mode(stat.st_mode) == FileType::RegularFile && stat.st_nlink == 1
}

/// Open only a single direct child relative to the pinned directory.
/// NOFOLLOW alone would still allow a symlink in an intermediate component.
///
/// # Errors
///
/// Reports absence as `NotFound`, rejects invalid leaf names and non-single
/// regular files, and propagates other filesystem errors.
pub fn regular_file(dir: impl AsFd, name: &OsStr) -> io::Result<File> {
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

/// Copy a whole payload into a private output, checking its physical length.
///
/// `size` must already be within the caller's byte budget. At most `size + 1`
/// bytes reach the output. Discard the output on failure; only success
/// establishes length, not the payload's identity or immutability.
///
/// # Errors
///
/// Rejects short and overlong sources and a size that leaves no room for the
/// extra byte. Propagates source and output I/O errors.
pub fn copy_exact_file(source: impl Read, output: &mut impl Write, size: u64) -> io::Result<()> {
    let invalid = io::ErrorKind::InvalidData;
    let limit = size.checked_add(1).ok_or(invalid)?;
    if io::copy(&mut source.take(limit), output)? != size {
        return Err(invalid.into());
    }
    Ok(())
}
