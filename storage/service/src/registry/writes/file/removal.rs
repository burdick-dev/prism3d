use std::fs::File;
use std::io::ErrorKind;

use prism3d_contracts::storage::objects_v1::{ObjectRef, StorageError};
use rustix::fs::{self, AtFlags};
use rustix::io::Errno;

use super::{Stamp, confirm, digest, linked_stamp, name, regular_file, uncertain};
use crate::registry::store::Reclaim;

/// Only a private, single-link file matching the journal may enter Removing.
/// Keep the exclusive descriptor through the commit, unlink and directory sync.
pub(in crate::registry::writes) struct Removal {
    root: File,
    leaf: String,
    locked: Option<(File, Stamp)>,
}

impl Removal {
    pub(in crate::registry::writes) fn open(
        root: File,
        reference: ObjectRef,
        stamp: Stamp,
        state: Reclaim,
    ) -> Result<Self, StorageError> {
        let leaf = name(reference.object);
        let locked = match regular_file(&root, leaf.as_ref()) {
            Ok(file) => {
                file.try_lock().map_err(super::lock_error)?;
                let content = reference.content;
                confirm(&file, content.bytes, stamp)?;
                if digest(&file, content.bytes)? != content.sha256 {
                    return Err(StorageError::Unverified);
                }
                if linked_stamp(&root, &leaf, &file)? != stamp {
                    return Err(StorageError::Uncertain);
                }
                Some((file, stamp))
            }
            // Only a recorded, previously verified removal can have crashed
            // between unlink and credit. Never infer that from absence alone.
            Err(error) if state == Reclaim::Removing && error.kind() == ErrorKind::NotFound => None,
            Err(error) => return Err(uncertain(error)),
        };
        Ok(Self { root, leaf, locked })
    }

    pub(in crate::registry::writes) fn remove(self) -> Result<(), StorageError> {
        if let Some((file, stamp)) = &self.locked {
            if linked_stamp(&self.root, &self.leaf, file)? != *stamp {
                return Err(StorageError::Uncertain);
            }
            fs::unlinkat(&self.root, self.leaf.as_str(), AtFlags::empty()).map_err(uncertain)?;
        }
        self.root.sync_all().map_err(uncertain)?;
        // On resume we may have observed absence before the journal
        // recheck. Never refund if the entry reappeared or probing failed.
        match fs::statat(&self.root, self.leaf.as_str(), AtFlags::SYMLINK_NOFOLLOW) {
            Err(Errno::NOENT) => Ok(()),
            _ => Err(StorageError::Uncertain),
        }
    }
}

#[cfg(test)]
mod tests {
    use prism3d_contracts::storage::objects_v1::Content;
    use sha2::{Digest, Sha256};
    use uuid::Uuid;

    use super::*;

    #[test]
    fn removal_checks_the_digest_and_rechecks_the_entry_after_the_journal_commit() {
        let temp = tempfile::tempdir().unwrap();
        let root = crate::directory(&temp.path().canonicalize().unwrap()).unwrap();
        let mut reference = ObjectRef {
            object: Uuid::new_v4().into(),
            content: Content {
                bytes: 4,
                sha256: [0; 32],
            },
        };
        let path = temp.path().join(name(reference.object));
        std::fs::write(&path, b"data").unwrap();
        let stamp = super::super::stamp(&path.metadata().unwrap());
        let prepare =
            |reference, state| Removal::open(root.try_clone().unwrap(), reference, stamp, state);
        assert_eq!(
            prepare(reference, Reclaim::Retained).err(),
            Some(StorageError::Unverified)
        );
        reference.content.sha256 = Sha256::digest(b"data").into();
        let removal = prepare(reference, Reclaim::Retained).unwrap();
        std::fs::rename(&path, temp.path().join("original")).unwrap();
        std::fs::write(&path, b"data").unwrap();
        assert_eq!(removal.remove(), Err(StorageError::Uncertain));
        assert_eq!(std::fs::read(&path).unwrap(), b"data");
        std::fs::remove_file(&path).unwrap();
        let retry = prepare(reference, Reclaim::Removing).unwrap();
        std::fs::write(&path, b"late").unwrap();
        assert_eq!(retry.remove(), Err(StorageError::Uncertain));
        assert_eq!(std::fs::read(path).unwrap(), b"late");
    }
}
