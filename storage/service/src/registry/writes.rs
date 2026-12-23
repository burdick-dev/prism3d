//! Owner-scoped local objects on the verified registry.

mod destination;
mod file;
mod port;
mod publication;
mod reader;
mod remote;
mod verifier;

pub(super) use reader::Readers;

use std::fmt::Display;
use std::ops::Deref;

use prism3d_contracts::storage::objects_v1::{
    ByteStream, OwnerAccess, OwnerGrant, OwnerId, StorageError, WriteId, WriteRequest, WriteStatus,
};

use super::store::{Disposition, State, Write};
use super::{LocalRegistry, RegistryError};

/// Storage-internal lifecycle bound to one registered owner's verifier.
///
/// This local adapter is not wired to any release. It does not reclaim bytes
/// or handle divergent restore.
pub struct LocalObjects<R> {
    registry: R,
    access: OwnerAccess,
}

impl<R: Deref<Target = LocalRegistry>> LocalObjects<R> {
    pub(super) fn new(registry: R, access: OwnerAccess) -> Self {
        Self { registry, access }
    }

    /// Bind this write ID to the exact request and charge the reservation once.
    ///
    /// # Errors
    ///
    /// Refuses unauthorized grants, changed requests, unverified destinations
    /// and insufficient or unknown capacity. An unresolved stage is `Uncertain`.
    pub async fn reserve(
        &self,
        grant: &OwnerGrant,
        request: WriteRequest,
    ) -> Result<WriteStatus, StorageError> {
        let owner = self.access.authorize(grant)?;
        let store = &self.registry.store;
        if let Some(write) = store.write(owner, request.id).await? {
            return retry(&write, request);
        }
        let Ok(bytes) = i64::try_from(request.content.bytes) else {
            return Err(StorageError::Capacity);
        };
        let budget = self
            .destination(owner, request.location)
            .await?
            .budget(request.content.bytes)
            .await?;
        // Even an empty file consumes space in the managed root.
        let charge = bytes.max(file::MIN_CHARGE);
        if store.reserve(owner, request, bytes, charge, budget).await? {
            return Ok(WriteStatus::Reserved);
        }
        // Another transaction bound the ID between lookup and insert.
        let write = store
            .write(owner, request.id)
            .await?
            .ok_or(StorageError::Uncertain)?;
        retry(&write, request)
    }

    /// Report durable write progress without changing state.
    ///
    /// # Errors
    ///
    /// Refuses unauthorized grants. No row in this owner scope is `Missing`;
    /// a stage without a durable completion is `Uncertain`, not `Reserved`.
    pub async fn write_status(
        &self,
        grant: &OwnerGrant,
        id: WriteId,
    ) -> Result<WriteStatus, StorageError> {
        let owner = self.access.authorize(grant)?;
        progress(&self.find(owner, id).await?)
    }

    /// Record that this write will not publish, without dropping its charge or bytes.
    ///
    /// # Errors
    ///
    /// Refuses unauthorized grants, unknown writes, and writes that already
    /// published. Retry after `Uncertain` using the original write ID.
    pub async fn abandon(&self, grant: &OwnerGrant, id: WriteId) -> Result<(), StorageError> {
        let owner = self.access.authorize(grant)?;
        let write = self.find(owner, id).await?;
        match write.disposition {
            Disposition::Abandoned => return Ok(()),
            Disposition::Published => return Err(StorageError::Conflict),
            Disposition::Pending => (),
        }
        let store = &self.registry.store;
        if store.abandon(&write).await? {
            return Ok(());
        }
        // A competing terminal decision may have won. In particular, the
        // tombstone is not permission to release a completed publication.
        match store
            .write(owner, id)
            .await?
            .map(|current| current.disposition)
        {
            Some(Disposition::Abandoned) => Ok(()),
            Some(Disposition::Published) => Err(StorageError::Conflict),
            Some(Disposition::Pending) | None => Err(StorageError::Uncertain),
        }
    }

    /// Copy the complete stream to a private candidate under the bound root.
    ///
    /// # Errors
    ///
    /// Refuses unauthorized grants, unverified destinations and any write not
    /// known to be `Reserved`. A short or overlong stream is `Unverified`. An
    /// interrupted attempt permits retry only after it removed its partial file
    /// and durably restored the reservation.
    pub async fn stage(
        &self,
        grant: &OwnerGrant,
        id: WriteId,
        source: &mut dyn ByteStream,
    ) -> Result<(), StorageError> {
        let owner = self.access.authorize(grant)?;
        let write = self.find(owner, id).await?;
        if write.disposition != Disposition::Pending || write.state != State::Reserved {
            return Err(StorageError::Conflict);
        }
        let destination = self.destination(owner, write.location()).await?;
        let reference = write.reference()?;
        let store = &self.registry.store;
        if !store
            .transition(&write, &[State::Reserved], State::Staging, None)
            .await?
        {
            return Err(StorageError::Conflict);
        }
        // Cancellation can leave a worker running or a complete file without a
        // receipt. The durable claim fences every retry in either case.
        let staged = destination.stage(reference, source).await?;
        let (state, stamp, result) = match &staged {
            file::Stage::Complete(stamp) => (State::Staged, Some(stamp.as_slice()), Ok(())),
            file::Stage::Discarded(error) => (State::Reserved, None, Err(*error)),
        };
        if !store
            .transition(&write, &[State::Staging], state, stamp)
            .await?
        {
            return Err(StorageError::Uncertain);
        }
        result
    }

    /// Read the actual staged file back and record exact length and SHA-256 evidence.
    ///
    /// # Errors
    ///
    /// Refuses unauthorized grants, incomplete staging and an unverified root.
    /// Changed bytes are `Unverified`; a replaced candidate is `Uncertain`.
    pub async fn verify(&self, grant: &OwnerGrant, id: WriteId) -> Result<(), StorageError> {
        let owner = self.access.authorize(grant)?;
        let write = self.find(owner, id).await?;
        if write.disposition != Disposition::Pending {
            return Err(StorageError::Conflict);
        }
        let stamp = match write.state {
            State::Reserved => return Err(StorageError::Conflict),
            State::Staging => return Err(StorageError::Uncertain),
            State::Staged | State::Verified => saved_stamp(&write)?,
        };
        let reference = write.reference()?;
        let destination = self.destination(owner, write.location()).await?;
        let found = destination.verify(reference, stamp).await?;
        if reference.content.sha256 != found.sha256 {
            return Err(StorageError::Unverified);
        }
        if found.stamp != stamp {
            return Err(StorageError::Uncertain);
        }
        if !self
            .registry
            .store
            .transition(
                &write,
                &[State::Staged, State::Verified],
                State::Verified,
                Some(&stamp),
            )
            .await?
        {
            return Err(StorageError::Uncertain);
        }
        Ok(())
    }

    async fn find(&self, owner: OwnerId, id: WriteId) -> Result<Write, StorageError> {
        self.registry
            .store
            .write(owner, id)
            .await?
            .ok_or(StorageError::Missing)
    }
}

fn saved_stamp(write: &Write) -> Result<file::Stamp, StorageError> {
    write
        .stamp
        .as_deref()
        .ok_or(StorageError::Uncertain)?
        .try_into()
        .map_err(uncertain)
}

fn local_error(error: RegistryError) -> StorageError {
    tracing::warn!(%error, "cannot open storage destination");
    match error {
        RegistryError::Missing => StorageError::Missing,
        RegistryError::WrongRoot(_) => StorageError::WrongRoot,
        RegistryError::Unavailable(_) | RegistryError::Worker(_) => StorageError::Unavailable,
        RegistryError::InvalidName | RegistryError::Conflict | RegistryError::Database(_) => {
            StorageError::Uncertain
        }
    }
}

fn retry(write: &Write, request: WriteRequest) -> Result<WriteStatus, StorageError> {
    if !write.matches(request) {
        return Err(StorageError::Conflict);
    }
    progress(write)
}

fn progress(write: &Write) -> Result<WriteStatus, StorageError> {
    match write.disposition {
        Disposition::Published => return Ok(WriteStatus::Published(write.reference()?)),
        Disposition::Abandoned => return Ok(WriteStatus::Abandoned),
        Disposition::Pending => (),
    }
    match write.state {
        State::Reserved => Ok(WriteStatus::Reserved),
        State::Staging => Err(StorageError::Uncertain),
        State::Staged => Ok(WriteStatus::Staged),
        State::Verified => Ok(WriteStatus::Verified),
    }
}

pub(super) fn uncertain(error: impl Display) -> StorageError {
    tracing::warn!(%error, "cannot establish local write state");
    StorageError::Uncertain
}
