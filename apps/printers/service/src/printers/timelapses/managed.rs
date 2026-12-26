//! Machines owns the write intent, clip identity and decision to link bytes.
//! Storage owns placement, verification and the immutable publication.
mod retirement;
mod store;
#[cfg(all(test, any(target_os = "linux", target_os = "macos")))]
pub(super) mod tests;
#[cfg(any(target_os = "linux", target_os = "macos"))]
mod tiering;

use std::sync::Arc;
use std::time::Duration;

use prism3d_contracts::storage::objects_v1::{
    ByteRange, ByteStream, Content, LocationId, ManagedObjects, ObjectRef, Operation, OwnerAccess,
    OwnerGrant, StorageError, WriteRequest, WriteStatus, bind_owner,
};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use super::MAX_VIDEO;
use crate::database::{Pool, Transaction};
pub(super) use store::lock_render;

// Stable within a Storage installation, independent of every job and printer.
const MACHINES: Uuid = Uuid::from_u128(0x9eb4a214_7070_4fa8_85a2_d71d92d9c7ef);

/// A release-scoped capability, never a clip ID, user credential or saved grant.
pub struct ClipStorage {
    lineage: Uuid,
    location: LocationId,
    port: Arc<dyn ManagedObjects>,
    grant: OwnerGrant,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    tiers: Option<Arc<tiering::Objects>>,
    // Release cannot pass a live move permit. Machine control and clip
    // mutations never take this lock: they only journal their decisions.
    placement: Arc<tokio::sync::RwLock<()>>,
}

#[derive(Debug, thiserror::Error)]
pub enum ClipStorageError {
    #[error("could not confirm the Machines clip journal")]
    Journal(#[from] sqlx::Error),
    #[error("could not store the selected timelapse: {0}")]
    Storage(#[from] StorageError),
}

// Bound a complete Storage transfer independently of the encoder deadline.
const TRANSFER: Duration = Duration::from_secs(600);

#[derive(Clone, Copy)]
pub(super) enum Purpose {
    Capture,
    Replace(Uuid),
    Copy(Uuid),
    Migrate,
}

#[derive(Clone, Copy)]
pub(super) struct Selection {
    pub clip: Uuid,
    pub revision: Uuid,
    pub purpose: Purpose,
}

impl Selection {
    fn operation(self) -> (&'static str, Uuid) {
        match self.purpose {
            Purpose::Capture => ("capture", self.revision),
            Purpose::Replace(id) => ("replace", id),
            Purpose::Copy(id) => ("copy", id),
            Purpose::Migrate => ("migrate", self.revision),
        }
    }
}

pub(super) struct Publication {
    selection: Selection,
    request: WriteRequest,
    reference: ObjectRef,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    assignment: Option<Box<prism3d_storage::registry::PolicyAssignment>>,
}

impl Publication {
    /// Record the receipt on the same writer as the guarded clip change.
    pub(super) async fn link(self, tx: &mut Transaction<'_>) -> sqlx::Result<Uuid> {
        store::link(tx, self).await
    }
}

impl ClipStorage {
    /// Trusted composition supplies the installation lineage, the location
    /// for new writes and a factory backed by that installation's registry.
    #[must_use]
    pub fn new(
        lineage: Uuid,
        location: LocationId,
        objects: impl FnOnce(OwnerAccess) -> Arc<dyn ManagedObjects>,
    ) -> Self {
        let (grant, access) = bind_owner(MACHINES.into());
        Self {
            lineage,
            location,
            port: objects(access),
            grant,
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            tiers: None,
            placement: Arc::default(),
        }
    }

    pub(crate) async fn bind(pool: &Pool, storage: Option<&Self>) -> sqlx::Result<()> {
        store::bind(pool, storage.map(|s| s.lineage)).await
    }

    pub(super) async fn open(
        &self,
        reference: ObjectRef,
        range: ByteRange,
    ) -> Result<Box<dyn ByteStream>, StorageError> {
        tokio::time::timeout(
            TRANSFER,
            self.port.open_range(&self.grant, reference, range),
        )
        .await
        .or(Err(StorageError::Unavailable))?
    }

    pub(super) async fn put(
        &self,
        pool: &Pool,
        selection: Selection,
        data: Vec<u8>,
    ) -> Result<(Publication, Vec<u8>), ClipStorageError> {
        if !(1..=MAX_VIDEO).contains(&data.len()) {
            return Err(StorageError::Unverified.into());
        }
        let (data, content) = tokio::task::spawn_blocking(move || {
            let content = Content {
                bytes: data.len() as u64,
                sha256: Sha256::digest(&data).into(),
            };
            (data, content)
        })
        .await
        .map_err(|_join| StorageError::Unavailable)?;
        let request = store::claim(pool, selection, self.location, content).await?;
        let reference = tokio::time::timeout(TRANSFER, self.publish(request, &data))
            .await
            .map_err(|_elapsed| StorageError::Uncertain)??;
        Ok((
            Publication {
                selection,
                request,
                reference,
                #[cfg(any(target_os = "linux", target_os = "macos"))]
                assignment: self.assignment_for(selection.purpose).await?.map(Box::new),
            },
            data,
        ))
    }

    async fn publish(&self, request: WriteRequest, data: &[u8]) -> Result<ObjectRef, StorageError> {
        let id = request.id;
        let progress = self.port.reserve(&self.grant, request).await?;
        let reference = match progress {
            WriteStatus::Abandoned => return Err(StorageError::Conflict),
            WriteStatus::Published(reference) => reference,
            WriteStatus::Reserved | WriteStatus::Staged | WriteStatus::Verified => {
                if progress == WriteStatus::Reserved {
                    self.port.stage(&self.grant, id, &mut Bytes(data)).await?;
                }
                self.port.verify(&self.grant, id).await?;
                self.port.publish(&self.grant, id).await?
            }
        };
        if reference.content != request.content {
            return Err(StorageError::Unverified);
        }
        // A historical receipt may have been released. Do not relink it.
        self.open(
            reference,
            ByteRange {
                offset: 0,
                length: 0,
            },
        )
        .await?;
        Ok(reference)
    }

    /// Explicit offline transition before starting the Machines runtime.
    /// Run with exclusive ownership of the database. A retry skips already
    /// linked clips and leaves queued/running edit inputs inline.
    ///
    /// # Errors
    /// Stops at the first unconfirmed copy or changed selection. Completed
    /// clips stay linked and the current inline source remains authoritative
    /// unless its own transaction committed.
    pub async fn migrate_inline(&self, pool: &Pool) -> Result<u64, ClipStorageError> {
        Self::bind(pool, Some(self)).await?;
        let mut count = 0;
        while let Some((clip, revision, video)) = store::next_inline(pool).await? {
            let selection = Selection {
                clip,
                revision,
                purpose: Purpose::Migrate,
            };
            let (published, original) = self.put(pool, selection, video).await?;
            store::switch_inline(pool, published, original).await?;
            count += 1;
        }
        Ok(count)
    }
}

struct Bytes<'a>(&'a [u8]);

impl ByteStream for Bytes<'_> {
    fn read<'a>(&'a mut self, buffer: &'a mut [u8]) -> Operation<'a, usize> {
        Box::pin(async move {
            let n = self.0.len().min(buffer.len());
            buffer[..n].copy_from_slice(&self.0[..n]);
            self.0 = &self.0[n..];
            Ok(n)
        })
    }
}
