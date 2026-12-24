use std::fs::File;
use std::sync::Mutex;

use prism3d_contracts::storage::objects_v1::{OwnerId, StorageError};
use rustix::fs::{FallocateFlags, fallocate};

use crate::registry::buckets::{ScratchCharge, ScratchPool};
use crate::s3::spool_io;

use super::{file, uncertain};

// Serialize the free-space sample and allocation across Storage handles in
// this process. The filesystem accounts for the allocated blocks until the
// anonymous file closes, including while a reader retains their copy.
static ALLOCATION: Mutex<()> = Mutex::new(());

pub(super) async fn open(
    pool: &ScratchPool,
    owner: OwnerId,
    bytes: u64,
) -> Result<(File, ScratchCharge), StorageError> {
    let charge = pool.charge(owner)?;
    file::blocking(move || Ok((allocate(bytes)?, charge))).await
}

fn allocate(bytes: u64) -> Result<File, StorageError> {
    let spool = tempfile::tempfile().map_err(spool_io)?;
    let _allocation = ALLOCATION.lock().map_err(uncertain)?;
    let available = u64::try_from(file::capacity(&spool)?).map_err(uncertain)?;
    if bytes > available {
        return Err(StorageError::Capacity);
    }
    reserve_blocks(&spool, bytes)?;
    Ok(spool)
}

fn reserve_blocks(spool: &File, bytes: u64) -> Result<(), StorageError> {
    // set_len alone would create a sparse file and allow concurrent copies to
    // admit against the same free bytes. Don't fall back on an unknown filesystem.
    if bytes != 0 {
        fallocate(spool, FallocateFlags::empty(), 0, bytes)
            .map_err(|error| spool_io(error.into()))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::MetadataExt;

    use super::*;

    #[test]
    fn scratch_allocates_blocks_instead_of_only_setting_the_length() {
        const BYTES: u64 = 1024 * 1024;
        let spool = allocate(BYTES).unwrap();
        let metadata = spool.metadata().unwrap();
        assert_eq!(metadata.len(), BYTES);
        assert!(metadata.blocks() * 512 >= BYTES);
    }

    #[test]
    fn a_refused_block_reservation_is_not_a_successful_spool() {
        use rustix::fs::{Mode, OFlags, openat};

        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().canonicalize().unwrap();
        let dir = crate::directory(&path).unwrap();
        drop(
            openat(
                &dir,
                "spool",
                OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL,
                Mode::RUSR | Mode::WUSR,
            )
            .unwrap(),
        );
        let read_only = crate::regular_file(&dir, std::ffi::OsStr::new("spool")).unwrap();

        assert_eq!(
            reserve_blocks(&read_only, 1024 * 1024),
            Err(StorageError::Unavailable)
        );
        assert_eq!(read_only.metadata().unwrap().len(), 0);
    }

    #[tokio::test]
    async fn a_space_refusal_does_not_hold_a_transfer_slot() {
        let pool = ScratchPool::default();
        let owner = uuid::Uuid::new_v4().into();
        let _first = open(&pool, owner, 1).await.unwrap();
        assert_eq!(
            open(&pool, owner, u64::MAX).await.err(),
            Some(StorageError::Capacity)
        );
        open(&pool, owner, 1).await.unwrap();
    }
}
