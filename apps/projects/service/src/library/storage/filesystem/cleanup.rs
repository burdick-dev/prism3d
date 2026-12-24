use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::time::Duration;

use prism3d_storage::registry::PENDING_FILE_PREFIX as PENDING;
use rustix::fs::{self, AtFlags, Dir};
use rustix::io::Errno;
use uuid::Uuid;

use super::{ApiError, BlobKey, Filesystem, Root};

const ABANDONED: Duration = Duration::from_secs(24 * 60 * 60);

impl Filesystem {
    pub(in crate::library::storage) async fn delete(
        &self,
        keys: BTreeSet<BlobKey>,
    ) -> Result<(), ApiError> {
        self.with_root("delete unused parts", move |root| {
            for key in keys {
                root.unlink(key.to_string().as_ref())?;
            }
            root.0.sync_all()
        })
        .await
    }

    /// Remove files a crash left half-written. They were never published
    /// under a content hash, so nothing can refer to them.
    pub(in crate::library) async fn sweep(&self) -> Result<(), ApiError> {
        self.with_root("remove partial files", |root| root.sweep())
            .await
    }
}

impl Root {
    fn unlink(&self, name: &OsStr) -> io::Result<()> {
        match fs::unlinkat(&self.0, name, AtFlags::empty()) {
            Ok(()) | Err(Errno::NOENT) => Ok(()),
            Err(error) => Err(error.into()),
        }
    }

    fn sweep(&self) -> io::Result<()> {
        for entry in Dir::read_from(&self.0)? {
            let entry = entry?;
            let name = OsStr::from_bytes(entry.file_name().to_bytes());
            if is_pending(name) && self.is_abandoned(name) {
                self.unlink(name)?;
            }
        }
        Ok(())
    }

    /// Leave anything unexpected alone, including a file that has just been
    /// published under its final name.
    fn is_abandoned(&self, name: &OsStr) -> bool {
        name.to_str()
            .and_then(|name| self.file(name).ok()?.metadata().ok()?.modified().ok())
            .and_then(|modified| modified.elapsed().ok())
            .is_some_and(|age| age >= ABANDONED)
    }
}

fn is_pending(name: &OsStr) -> bool {
    name.to_str()
        .and_then(|name| name.strip_prefix(PENDING))
        .is_some_and(|id| Uuid::try_parse(id).is_ok())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::{File, create_dir, read_dir, write};
    use std::time::SystemTime;

    #[test]
    fn a_sweep_removes_only_old_partial_files() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path();
        let root = Root::open(&path.canonicalize().unwrap()).unwrap();
        let old = format!("{PENDING}{}", Uuid::new_v4());
        let recent = format!("{PENDING}{}", Uuid::new_v4());
        let folder = format!("{PENDING}{}", Uuid::new_v4());
        let blob = "a".repeat(64);
        let mut kept = vec![recent.clone(), blob.clone(), format!("{PENDING}notes")];
        for name in kept.iter().chain([&old]) {
            write(path.join(name), b"partial").unwrap();
        }
        for name in [&old, &blob, &kept[2]] {
            let file = File::options().write(true).open(path.join(name)).unwrap();
            file.set_modified(SystemTime::now() - ABANDONED).unwrap();
        }
        create_dir(path.join(&folder)).unwrap();
        kept.push(folder);
        root.sweep().unwrap();
        let mut left: Vec<_> = read_dir(path)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        left.sort();
        kept.sort();
        assert_eq!(left, kept);
    }
}
