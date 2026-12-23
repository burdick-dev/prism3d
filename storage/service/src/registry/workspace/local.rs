//! All directory descriptors stay here, including the pinned `Projects/` child.

mod write;

use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::PathBuf;

use rustix::fs::{self, AtFlags, Dir, Mode, Stat};
use rustix::io::Errno;

use crate::{OpenRootError, RootMarkerId, directory_flags, open_verified_root, regular_file};

pub use write::{PENDING_FILE_PREFIX, publish_new_file};

/// Reopens only the fixed `Projects` child of one bound root.
#[derive(Clone)]
pub struct LocalWorkspace {
    path: PathBuf,
    marker: &'static str,
    expected: RootMarkerId,
}

/// Whether an operation may create a missing native directory.
#[derive(Clone, Copy)]
pub enum WorkspaceMode {
    /// A read must not create a working directory.
    Existing,
    /// Create the directory if it does not exist.
    Create,
}

/// The root could not be verified, or its workspace child could not be opened.
#[derive(Debug, thiserror::Error)]
pub enum OpenWorkspaceError {
    /// The saved root identity could not be established.
    #[error(transparent)]
    Root(#[from] OpenRootError),
    /// The root was verified, but its `Projects` child was not accessible.
    #[error("cannot open Projects directory")]
    Directory(#[source] io::Error),
}

impl From<OpenWorkspaceError> for io::Error {
    fn from(error: OpenWorkspaceError) -> Self {
        match error {
            OpenWorkspaceError::Root(cause) => cause.into(),
            OpenWorkspaceError::Directory(cause) => cause,
        }
    }
}

impl LocalWorkspace {
    pub(super) fn new(path: PathBuf, marker: &'static str, expected: RootMarkerId) -> Self {
        Self {
            path,
            marker,
            expected,
        }
    }

    /// Reuse confined native operations in the standalone legacy adapter.
    ///
    /// The caller already owns the explicitly configured legacy binding.
    /// This never looks up, enrolls, or adopts a root in the Storage registry.
    #[must_use]
    pub fn standalone(path: PathBuf, expected: RootMarkerId) -> Self {
        Self::new(path, ".prism3d-projects", expected)
    }

    /// Pin the fixed native child after checking the saved root marker.
    ///
    /// # Errors
    ///
    /// Refuses unverified roots, missing children on reads, and children that
    /// cannot be opened without following a symlink. Performs blocking I/O.
    pub fn open(&self, mode: WorkspaceMode) -> Result<WorkspaceDirectory, OpenWorkspaceError> {
        let root = open_verified_root(&self.path, self.marker, self.expected)?;
        open_child(&root, "Projects", mode).map_err(OpenWorkspaceError::Directory)
    }
}

/// A pinned directory below the verified native root.
///
/// Operations take one literal name at a time and never expose the directory
/// descriptor. Files returned by `file` are readonly single-link regular files.
pub struct WorkspaceDirectory(File);

impl WorkspaceDirectory {
    /// Open a single child directory without following symlinks.
    ///
    /// # Errors
    ///
    /// Refuses invalid names and propagates directory I/O errors.
    pub fn child(&self, name: &str, mode: WorkspaceMode) -> io::Result<Self> {
        open_child(&self.0, name, mode)
    }

    /// Open a regular, single-link child file for reading.
    ///
    /// # Errors
    ///
    /// Refuses invalid names, links, special files, and unavailable entries.
    pub fn file(&self, name: &str) -> io::Result<File> {
        regular_file(&self.0, name.as_ref())
    }

    /// Stat this pinned directory, not the name through which it was reached.
    ///
    /// # Errors
    ///
    /// Returns filesystem metadata errors.
    pub fn metadata(&self) -> io::Result<Stat> {
        Ok(fs::fstat(&self.0)?)
    }

    /// Stat a literal child without following symlinks.
    ///
    /// # Errors
    ///
    /// Refuses invalid names and propagates filesystem metadata errors.
    pub fn stat(&self, name: &str) -> io::Result<Stat> {
        check_name(name)?;
        Ok(fs::statat(&self.0, name, AtFlags::SYMLINK_NOFOLLOW)?)
    }

    /// Iterate literal direct-child names, excluding the two dot entries.
    ///
    /// # Errors
    ///
    /// Returns directory-open or iteration errors rather than a partial list.
    pub fn names(&self) -> io::Result<impl Iterator<Item = io::Result<OsString>>> {
        Ok(Dir::read_from(&self.0)?.filter_map(|entry| match entry {
            Ok(entry) if matches!(entry.file_name().to_bytes(), b"." | b"..") => None,
            Ok(entry) => Some(Ok(
                OsStr::from_bytes(entry.file_name().to_bytes()).to_owned()
            )),
            Err(error) => Some(Err(error.into())),
        }))
    }

    /// Try to serialize writers using this stable directory until it closes.
    ///
    /// # Errors
    ///
    /// Returns contention or filesystem locking errors.
    pub fn try_lock(&self) -> io::Result<()> {
        Ok(self.0.try_lock()?)
    }
}

fn check_name(name: &str) -> io::Result<()> {
    if matches!(name, "" | "." | "..") || name.contains(['/', '\\', '\0']) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok(())
}

fn open_child(dir: &File, name: &str, mode: WorkspaceMode) -> io::Result<WorkspaceDirectory> {
    check_name(name)?;
    if let WorkspaceMode::Create = mode {
        match fs::mkdirat(dir, name, Mode::RWXU) {
            Ok(()) => dir.sync_all()?,
            Err(Errno::EXIST) => (),
            Err(error) => return Err(error.into()),
        }
    }
    Ok(WorkspaceDirectory(
        fs::openat(dir, name, directory_flags(), Mode::empty())?.into(),
    ))
}
