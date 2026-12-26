//! Projects' journal and exact references into the Storage owner.

mod reader;
mod store;
#[cfg(all(test, any(target_os = "linux", target_os = "macos")))]
mod tests;

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use prism3d_contracts::storage::objects_v1::{
    ByteRange, ByteStream, Content, LocationId, LocationVerifier, ManagedObjects, ObjectRef,
    OwnerGrant, StorageError, WriteStatus,
};
use uuid::Uuid;

#[cfg(any(target_os = "linux", target_os = "macos"))]
use prism3d_contracts::storage::objects_v1::bind_owner;
#[cfg(any(target_os = "linux", target_os = "macos"))]
use prism3d_storage::registry::{LocalRegistry, Locations, ProjectsWorkspace, Workspace};

use super::original::Original;
use crate::database::{Pool, Read, Transaction};
use crate::three_mf::BlobKey;
pub(super) use reader::VerifiedReader;
pub(super) use store::{DIGEST_BATCH, binding, pending_inputs, publication, published};

/// Projects' durable namespace in each Storage installation.
pub const PROJECTS_OWNER: Uuid = Uuid::from_u128(0x76cab827_5675_4551_9617_dc1239e0dd6f);

/// A release-authorized Storage port for the sole Projects owner.
#[derive(Clone)]
pub struct ManagedStorage {
    pub(super) lineage: Uuid,
    port: Arc<dyn ManagedObjects>,
    verifier: Arc<dyn LocationVerifier>,
    pub(super) grant: Arc<OwnerGrant>,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    pub(super) tiers: Option<Arc<prism3d_storage::registry::LocalObjects<Arc<LocalRegistry>>>>,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    locations: Option<Locations>,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    workspace: Option<ProjectsWorkspace>,
    initial: Option<(LocationId, String)>,
}

impl ManagedStorage {
    /// Bind Projects to its port and process-local grant. Trusted composition
    /// supplies the verified Storage history, not a new random ID on restart.
    #[must_use]
    pub fn new<T: ManagedObjects + LocationVerifier + 'static>(
        lineage: Uuid,
        port: Arc<T>,
        grant: OwnerGrant,
    ) -> Self {
        Self {
            lineage,
            verifier: port.clone(),
            port,
            grant: Arc::new(grant),
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            tiers: None,
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            locations: None,
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            workspace: None,
            initial: None,
        }
    }

    /// Bind the release's one Storage registry to the stable Projects owner.
    /// The initial location is considered only before Projects has a default.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[must_use]
    pub fn from_registry(lineage: Uuid, registry: Arc<LocalRegistry>, initial: LocationId) -> Self {
        let (grant, access) = bind_owner(PROJECTS_OWNER.into());
        let port = Arc::new(registry.owned_objects(access));
        let mut storage = Self::new(lineage, port.clone(), grant);
        storage.tiers = Some(port);
        storage.locations = Some(registry.locations());
        storage.workspace = Some(registry.projects_workspace());
        storage.initial = Some((initial, "Workshop Library".into()));
        storage
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    pub(super) fn locations(&self) -> Option<&Locations> {
        self.locations.as_ref()
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    pub(super) fn is_initial(&self, id: LocationId) -> bool {
        self.initial
            .as_ref()
            .is_some_and(|(initial, _)| *initial == id)
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    pub(super) async fn workspace(&self, location: LocationId) -> Result<Workspace, Error> {
        Ok(self
            .workspace
            .as_ref()
            .ok_or(StorageError::Unavailable)?
            .at(location)
            .await?)
    }

    pub(crate) async fn bind(pool: &Pool, storage: Option<&Self>) -> Result<(), BindError> {
        store::bind(pool, storage).await
    }

    pub(super) async fn put(
        &self,
        pool: &Pool,
        location: LocationId,
        content: Content,
        stream: &mut dyn ByteStream,
    ) -> Result<ObjectRef, Error> {
        let intent = store::claim(pool, location, content).await?;
        if let Some(object) = intent.object {
            // Never start a new Storage allocation against a missing historical
            // receipt. An existing Projects link cannot be rebound by retry.
            return self.confirm(ObjectRef { object, content }).await;
        }
        let progress = self.port.reserve(&self.grant, intent.request).await?;
        let id = intent.request.id;
        let reference = match progress {
            WriteStatus::Published(reference) => self.confirm(reference).await?,
            WriteStatus::Verified => {
                let receipt = self.port.publish(&self.grant, id).await?;
                self.confirm(receipt).await?
            }
            WriteStatus::Reserved | WriteStatus::Staged => {
                if progress == WriteStatus::Reserved {
                    self.port.stage(&self.grant, id, stream).await?;
                }
                self.port.verify(&self.grant, id).await?;
                self.port.publish(&self.grant, id).await?
            }
            WriteStatus::Abandoned => return Err(Error::Evidence),
        };
        if reference.content != content {
            return Err(Error::Evidence);
        }
        store::finish(pool, intent.request, reference.object).await?;
        Ok(reference)
    }

    async fn confirm(&self, reference: ObjectRef) -> Result<ObjectRef, Error> {
        // A retained receipt is historical; even a zero range must check the
        // live object and its destination before a domain link can commit.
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

    pub(super) async fn reference<'a, 't: 'a>(
        &self,
        db: impl Into<Read<'a, 't>>,
        location: LocationId,
        content: Content,
    ) -> Result<ObjectRef, Error> {
        let reference = store::reference(db, location, content.sha256).await?;
        if reference.content != content {
            return Err(Error::Evidence);
        }
        Ok(reference)
    }

    pub(super) async fn by_digest<'a, 't: 'a>(
        &self,
        db: impl Into<Read<'a, 't>>,
        location: LocationId,
        sha256: [u8; 32],
    ) -> Result<ObjectRef, Error> {
        store::reference(db, location, sha256).await
    }

    pub(super) async fn parts(
        &self,
        pool: &Pool,
        location: LocationId,
        keys: &[BlobKey],
    ) -> Result<BTreeMap<[u8; 32], ObjectRef>, Error> {
        store::parts(pool, location, keys).await
    }

    pub(super) async fn open(
        &self,
        reference: ObjectRef,
        range: ByteRange,
    ) -> Result<Box<dyn ByteStream>, Error> {
        Ok(self.port.open_range(&self.grant, reference, range).await?)
    }

    pub(super) async fn check_location(&self, location: LocationId) -> Result<(), Error> {
        Ok(self.verifier.check_location(&self.grant, location).await?)
    }

    /// Called with the Projects location locked against link creation, only for
    /// digests no longer reachable by its records or holds.
    pub(super) async fn queue_release(
        tx: &mut Transaction<'_>,
        location: Uuid,
        keys: impl IntoIterator<Item = BlobKey>,
    ) -> Result<(), Error> {
        store::queue_release(tx, location, keys).await
    }

    pub(super) async fn replay_releases(&self, pool: &Pool) -> Result<(), Error> {
        let mut confirmed = Vec::new();
        let mut failed = Vec::new();
        for request in store::releases(pool).await? {
            let id = Uuid::from(request.id);
            match self.port.release(&self.grant, request).await {
                Ok(()) => confirmed.push(id),
                Err(error) => {
                    tracing::warn!(%error, release = %id, "Storage has not confirmed the Library release");
                    failed.push(id);
                }
            }
        }
        if !confirmed.is_empty() || !failed.is_empty() {
            store::record_replay(pool, &confirmed, &failed).await?;
        }
        Ok(())
    }
}

/// Allow a bounded request to stream large objects at 1 MiB/s even when
/// Storage must verify a full private copy before Projects can read it.
pub(super) fn transfer_timeout(bytes: u64) -> Duration {
    const MIB: u64 = 1024 * 1024;
    const MAX_STREAM_SECONDS: u64 = 5 * 1024;
    super::STORAGE_TIMEOUT + Duration::from_secs(bytes.div_ceil(MIB).min(MAX_STREAM_SECONDS))
}

pub(super) fn original_content(original: &Original) -> Content {
    Content {
        bytes: original.size,
        sha256: original.sha256.bytes(),
    }
}

#[derive(Debug, thiserror::Error)]
pub(super) enum Error {
    #[error("Projects' managed reference is missing or does not match")]
    Evidence,
    #[error("managed content size is outside its stored range")]
    Size(#[from] std::num::TryFromIntError),
    #[error("managed content digest has {0} bytes; expected 32")]
    DigestLength(usize),
    #[error("could not establish Projects' managed references")]
    Database(#[from] sqlx::Error),
    #[error("Storage refused managed content")]
    Storage(#[from] StorageError),
}

/// Why Projects could not bind its persistent Storage history.
#[derive(Debug, thiserror::Error)]
pub enum BindError {
    #[error("Projects is already bound to different or unavailable Storage history")]
    History,
    #[error("pre-Milestone 1 Library databases are not supported by managed Storage")]
    LegacyLibrary,
    #[error("could not verify the Projects Storage history")]
    Database(#[from] sqlx::Error),
}
