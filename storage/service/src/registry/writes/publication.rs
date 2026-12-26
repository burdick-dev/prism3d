use std::ops::Deref;

use prism3d_contracts::storage::objects_v1::{
    ByteRange, ByteStream, ObjectId, ObjectRef, OwnerGrant, OwnerId, ReleaseRequest, StorageError,
    WriteId,
};

use super::reader::RangeReader;
use super::{LocalObjects, saved_stamp};
use crate::registry::LocalRegistry;
use crate::registry::store::{Disposition, State, Write};

impl<R: Deref<Target = LocalRegistry>> LocalObjects<R> {
    /// Commit a readable local version or return the original historical receipt.
    ///
    /// # Errors
    ///
    /// Refuses unauthorized grants, unverified writes and unopenable backing
    /// versions. `Uncertain` can mean the commit succeeded; reconcile by ID.
    pub async fn publish(
        &self,
        grant: &OwnerGrant,
        id: WriteId,
    ) -> Result<ObjectRef, StorageError> {
        let owner = self.access.authorize(grant)?;
        let write = self.find(owner, id).await?;
        let reference = write.reference()?;
        match write.disposition {
            Disposition::Published => return Ok(reference),
            Disposition::Abandoned => return Err(StorageError::Conflict),
            Disposition::Pending => (),
        }
        require_verified(write.state)?;
        let stamp = saved_stamp(&write)?;
        let opened = self
            .destination(owner, write.location())
            .await?
            .readable(reference, stamp, ())
            .await?;
        // No filesystem rename or second version: this update is the only
        // publication point. Keep the checked descriptor through the decision.
        let published = self.registry.store.publish(&write).await?;
        drop(opened);
        if published {
            return Ok(reference);
        }
        let observed = self
            .registry
            .store
            .write(owner, id)
            .await?
            .ok_or(StorageError::Uncertain)?;
        match observed.disposition {
            Disposition::Published if observed.reference()? == reference => Ok(reference),
            Disposition::Abandoned => Err(StorageError::Conflict),
            Disposition::Published | Disposition::Pending => Err(StorageError::Uncertain),
        }
    }

    /// Open exactly the selected logical range of a live owner reference.
    ///
    /// # Errors
    ///
    /// Refuses an unauthorized or missing live reference, mismatched metadata,
    /// out-of-bounds range or unverified backing version, even for a zero range.
    pub async fn open_range(
        &self,
        grant: &OwnerGrant,
        reference: ObjectRef,
        range: ByteRange,
    ) -> Result<Box<dyn ByteStream>, StorageError> {
        let owner = self.access.authorize(grant)?;
        loop {
            let write = self.live(owner, reference).await?;
            if !range.fits(reference.content.bytes) {
                return Err(StorageError::InvalidRange);
            }
            let destination = self.destination(owner, write.location()).await?;
            let reader = RangeReader::open(
                &self.registry.readers,
                owner,
                destination,
                write.reference()?,
                range,
                saved_stamp(&write)?,
            )
            .await?;
            if let Some(reader) = self
                .admit_reader(owner, reference, write.object(), reader)
                .await?
            {
                return Ok(reader);
            }
        }
    }

    async fn admit_reader(
        &self,
        owner: OwnerId,
        reference: ObjectRef,
        backing: ObjectId,
        reader: RangeReader,
    ) -> Result<Option<Box<dyn ByteStream>>, StorageError> {
        // Order admission with the pin held. Release rejects the open; a
        // switch before admission requires reopening on the new backing.
        if self.live(owner, reference).await?.object() != backing {
            return Ok(None);
        }
        Ok(Some(Box::new(reader)))
    }

    /// Record the owner's irrevocable logical release, without reclaiming bytes.
    ///
    /// # Errors
    ///
    /// Refuses unauthorized grants, missing publications, or a changed request
    /// or lifecycle state. An exact retry returns the saved result.
    pub async fn release(
        &self,
        grant: &OwnerGrant,
        request: ReleaseRequest,
    ) -> Result<(), StorageError> {
        let owner = self.access.authorize(grant)?;
        let store = &self.registry.store;
        let found = store.publication(owner, request.reference.object).await?;
        if let Some(write) = &found {
            match_reference(write, request.reference)?;
            if store.release(write, request.id).await? {
                return Ok(());
            }
        }
        // Check the receipt even for an unknown target. Reusing a saved ID
        // with a different or already released target isn't a new release.
        match store.release_receipt(owner, request.id).await? {
            Some(saved) => match_reference(&saved, request.reference),
            None if found.is_some() => Err(StorageError::Conflict),
            None => Err(StorageError::Missing),
        }
    }

    pub(super) async fn live(
        &self,
        owner: OwnerId,
        reference: ObjectRef,
    ) -> Result<Write, StorageError> {
        let write = self.lookup(owner, reference).await?;
        if !write.is_live() {
            return Err(StorageError::Missing);
        }
        match_reference(&write, reference)?;
        self.registry.store.backing(write).await
    }

    async fn lookup(&self, owner: OwnerId, reference: ObjectRef) -> Result<Write, StorageError> {
        self.registry
            .store
            .publication(owner, reference.object)
            .await?
            .ok_or(StorageError::Missing)
    }
}

fn match_reference(write: &Write, reference: ObjectRef) -> Result<(), StorageError> {
    if write.reference()? != reference {
        return Err(StorageError::Conflict);
    }
    Ok(())
}

fn require_verified(state: State) -> Result<(), StorageError> {
    match state {
        State::Verified => Ok(()),
        State::Staging => Err(StorageError::Uncertain),
        State::Reserved | State::Staged => Err(StorageError::Conflict),
    }
}

#[cfg(test)]
mod tests {
    use prism3d_contracts::storage::objects_v1::{Content, Operation, WriteRequest, bind_owner};
    use sha2::{Digest, Sha256};
    use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
    use uuid::Uuid;

    use super::*;
    use crate::registry::LocalRegistry;

    struct Empty;

    impl ByteStream for Empty {
        fn read<'a>(&'a mut self, _: &'a mut [u8]) -> Operation<'a, usize> {
            Box::pin(async { Ok(0) })
        }
    }

    #[tokio::test]
    async fn release_between_opening_the_fd_and_admission_refuses_the_reader_and_unpins() {
        let temp = tempfile::tempdir().unwrap();
        let local = temp.path().canonicalize().unwrap();
        let root = local.join("root");
        tokio::fs::create_dir(&root).await.unwrap();
        let pool = SqlitePoolOptions::new()
            .connect_with(
                SqliteConnectOptions::new()
                    .filename(local.join("storage.sqlite"))
                    .create_if_missing(true),
            )
            .await
            .unwrap();
        let registry = LocalRegistry::sqlite(pool, [("root".into(), root)].into())
            .await
            .unwrap();
        let location = registry.register("root", "Local").await.unwrap().id;
        let owner = Uuid::new_v4().into();
        let (grant, access) = bind_owner(owner);
        let objects = registry.objects(access);
        let intent = WriteRequest {
            id: Uuid::new_v4().into(),
            location,
            content: Content {
                bytes: 0,
                sha256: Sha256::digest(b"").into(),
            },
        };
        objects.reserve(&grant, intent).await.unwrap();
        objects.stage(&grant, intent.id, &mut Empty).await.unwrap();
        objects.verify(&grant, intent.id).await.unwrap();
        let reference = objects.publish(&grant, intent.id).await.unwrap();
        let destination = objects.destination(owner, location).await.unwrap();
        let stamp = saved_stamp(&objects.find(owner, intent.id).await.unwrap()).unwrap();
        let range = ByteRange {
            offset: 0,
            length: 0,
        };
        let reader = RangeReader::open(
            &registry.readers,
            owner,
            destination,
            reference,
            range,
            stamp,
        )
        .await
        .unwrap();
        assert!(!registry.readers.is_empty());
        objects
            .release(
                &grant,
                ReleaseRequest {
                    id: Uuid::new_v4().into(),
                    reference,
                },
            )
            .await
            .unwrap();
        assert_eq!(
            objects
                .admit_reader(owner, reference, reference.object, reader)
                .await
                .err(),
            Some(StorageError::Missing)
        );
        assert!(registry.readers.is_empty());
    }
}
