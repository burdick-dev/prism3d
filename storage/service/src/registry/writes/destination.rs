use std::fs::File;
use std::ops::Deref;

use prism3d_contracts::storage::objects_v1::{
    ByteStream, LocationId, ObjectRef, OwnerGrant, OwnerId, StorageError,
};

use crate::registry::buckets::{RemoteBucket, ScratchCharge};
use crate::registry::{LocalRegistry, destination_error};

use super::{LocalObjects, file, remote};

pub(super) enum Destination {
    Local(File),
    Bucket(RemoteBucket, OwnerId),
}

pub(super) struct Candidate {
    pub file: File,
    pub bytes: u64,
    pub stamp: file::Stamp,
    // The local directory was verified before this payload was opened.
    pub _root: Option<File>,
    // A private remote copy still consumes scratch until the last FD closes.
    pub _scratch: Option<ScratchCharge>,
}

impl<R: Deref<Target = LocalRegistry>> LocalObjects<R> {
    /// Check the selected destination's saved identity without accessing an
    /// object or returning a filesystem or bucket handle.
    ///
    /// # Errors
    ///
    /// Refuses an unauthorized grant or a destination that cannot prove its
    /// registered binding. A successful probe does not reserve capacity.
    pub async fn check_location(
        &self,
        grant: &OwnerGrant,
        location: LocationId,
    ) -> Result<(), StorageError> {
        let owner = self.access.authorize(grant)?;
        self.destination(owner, location).await.map(drop)
    }

    pub(super) async fn destination(
        &self,
        owner: OwnerId,
        location: LocationId,
    ) -> Result<Destination, StorageError> {
        self.registry.destination(owner, location).await
    }
}

impl LocalRegistry {
    pub(super) async fn destination(
        &self,
        owner: OwnerId,
        location: LocationId,
    ) -> Result<Destination, StorageError> {
        let binding = self
            .store
            .binding(location)
            .await
            .map_err(destination_error)?;
        if binding.bucket_binding.is_some() {
            let deployment = self.s3.as_ref().ok_or(StorageError::Unavailable)?;
            return Ok(Destination::Bucket(deployment.open(&binding).await?, owner));
        }
        let root = self.open_local(&binding).await.map_err(destination_error)?;
        Ok(Destination::Local(root))
    }
}

impl Destination {
    pub(super) async fn stage(
        self,
        reference: ObjectRef,
        source: &mut dyn ByteStream,
    ) -> Result<file::Stage, StorageError> {
        match self {
            Self::Local(root) => {
                file::stage(root, reference.object, reference.content.bytes, source).await
            }
            Self::Bucket(remote, owner) => remote::stage(remote, owner, reference, source).await,
        }
    }

    pub(super) async fn verify(
        self,
        reference: ObjectRef,
        stamp: file::Stamp,
    ) -> Result<file::Evidence, StorageError> {
        match self {
            Self::Local(root) => {
                file::verify(root, reference.object, reference.content.bytes).await
            }
            Self::Bucket(remote, owner) => {
                remote::readable(remote, owner, reference, stamp, ()).await?;
                Ok(file::Evidence {
                    sha256: reference.content.sha256,
                    stamp,
                })
            }
        }
    }

    /// Hold a freshly verified candidate through the placement decision.
    /// Remote reads already hash the entire private spool.
    pub(super) async fn verified_copy(
        self,
        reference: ObjectRef,
        stamp: file::Stamp,
    ) -> Result<Candidate, StorageError> {
        let local = matches!(self, Self::Local(_));
        let (candidate, ()) = self.readable(reference, stamp, ()).await?;
        if !local {
            return Ok(candidate);
        }
        file::blocking(move || {
            if file::digest(&candidate.file, candidate.bytes)? != reference.content.sha256 {
                return Err(StorageError::Unverified);
            }
            file::confirm(&candidate.file, candidate.bytes, candidate.stamp)?;
            Ok(candidate)
        })
        .await
    }

    /// Keep the pin with the worker preparing the exact readable backing even
    /// when its caller drops the open future.
    pub(super) async fn readable<P: Send + 'static>(
        self,
        reference: ObjectRef,
        stamp: file::Stamp,
        pin: P,
    ) -> Result<(Candidate, P), StorageError> {
        let bytes = reference.content.bytes;
        match self {
            Self::Local(root) => {
                file::blocking(move || {
                    let file = file::candidate(&root, reference.object, bytes, stamp)?;
                    Ok((
                        Candidate {
                            file,
                            bytes,
                            stamp,
                            _root: Some(root),
                            _scratch: None,
                        },
                        pin,
                    ))
                })
                .await
            }
            Self::Bucket(remote, owner) => {
                remote::readable(remote, owner, reference, stamp, pin).await
            }
        }
    }
}
