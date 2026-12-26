//! Storage's internal registry and its in-process capabilities.

mod admin;
mod bucket_admin;
mod buckets;
mod capacity;
pub mod deployment;
mod local;
mod locations;
mod policies;
mod root;
pub mod settings;
mod snapshot;
mod store;
mod workspace;
mod writes;

pub use crate::s3::S3Transport;
pub use admin::{Admin, AdminError};
pub use buckets::{BucketCredentials, BucketCustody, ProtectedBucket, S3Deployment};
pub use capacity::{Capacity, CapacityEdit, CapacitySettings, LocalSpace};
pub use locations::{BucketAddress, LocationDetails, LocationKind, Locations};
pub use policies::{PolicyAssignment, PolicySubject, PolicyVersion, SavedPolicy};
pub use workspace::{
    LocalWorkspace, OpenWorkspaceError, PENDING_FILE_PREFIX, ProjectsWorkspace, RemoteEntry,
    RemoteManifest, RemoteWorkspace, Workspace, WorkspaceDirectory, WorkspaceMode,
    publish_new_file,
};
pub use writes::{LocalObjects, ReclaimCoordinator, ReclaimFence, ReclaimTarget};
pub use writes::{PinMode, SnapshotCustody, SnapshotPermit, SnapshotPort};
pub use writes::{PlacementPolicy, TierPreview, TierTransition, TierTrigger, TierUnit};
pub use writes::{TierOutcome, TierStep, TieringOwner};
pub use writes::{TierReclaimTarget, TierRetirement};
pub use writes::{TransferRequest, TransferStatus};

use std::collections::BTreeMap;
use std::fs::File;
use std::io;
use std::path::PathBuf;
use std::sync::Arc;

use prism3d_contracts::storage::objects_v1::{LocationId, OwnerAccess, StorageError};
use sqlx::{PgPool, SqlitePool, migrate::MigrateError};
use uuid::Uuid;

use crate::OpenRootError;
use store::{Binding, Store};

static POSTGRES: sqlx::migrate::Migrator = sqlx::migrate!("./migrations/postgres");
static SQLITE: sqlx::migrate::Migrator = sqlx::migrate!("./migrations/sqlite");

/// A dedicated Storage database and an immutable snapshot of deployment-supplied roots.
///
/// A root key is not a display name. Only deployment configuration resolves it
/// to a path. The caller supplies dedicated, non-overlapping directories, and
/// must ensure a new root is ready before explicitly registering it.
pub struct LocalRegistry {
    store: Store,
    roots: BTreeMap<String, PathBuf>,
    local_quotas: BTreeMap<String, i64>,
    readers: writes::Readers,
    reclaim: Option<Box<dyn ReclaimCoordinator>>,
    s3: Option<S3Deployment>,
}

/// Metadata for a rename, not proof of root availability or permission to use it.
#[derive(Debug, PartialEq, Eq)]
pub struct Location {
    pub id: LocationId,
    pub name: String,
    pub revision: LocationRevision,
}

/// Persistent Storage identity and the stable ID reserved for release bootstrap.
/// This does not select the default of any owner and can precede enrollment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Installation {
    pub lineage: Uuid,
    pub initial: LocationId,
}

/// Opaque edit precondition from the last observed location metadata.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LocationRevision(Uuid);

/// A refusal or an inability to establish the registry or root state.
#[derive(Debug, thiserror::Error)]
pub enum RegistryError {
    #[error("a location name must have 1–80 non-control characters")]
    InvalidName,
    #[error("location not registered")]
    Missing,
    #[error("location edit conflicts with the registry or the root is not empty")]
    Conflict,
    #[error("local storage root unavailable")]
    Unavailable(#[source] io::Error),
    #[error("local storage root identity not verified")]
    WrongRoot(#[source] io::Error),
    #[error("local storage worker did not finish")]
    Worker(#[from] tokio::task::JoinError),
    // In particular, a database error does not prove that a write did not commit.
    #[error("cannot confirm local registry operation")]
    Database(#[from] sqlx::Error),
}

impl From<OpenRootError> for RegistryError {
    fn from(error: OpenRootError) -> Self {
        match error {
            OpenRootError::Unavailable(cause) => Self::Unavailable(cause),
            OpenRootError::WrongRoot(cause) => Self::WrongRoot(cause),
        }
    }
}

fn destination_error(error: RegistryError) -> StorageError {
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

impl LocalRegistry {
    /// Bind an internal object handle to one release-supplied owner verifier.
    #[must_use]
    pub fn objects(&self, access: OwnerAccess) -> LocalObjects<&Self> {
        LocalObjects::new(self, access)
    }

    /// Bind a shareable object port to one release-supplied owner verifier.
    ///
    /// The port shares this registry's destination configuration and reader
    /// leases with any other handles; its calls still require the exact grant.
    #[must_use]
    pub fn owned_objects(self: &Arc<Self>, access: OwnerAccess) -> LocalObjects<Arc<Self>> {
        LocalObjects::new(Arc::clone(self), access)
    }

    /// Apply only Storage's SQLite migrations to its private, local database.
    ///
    /// # Errors
    ///
    /// Returns the migration failure without starting a registry.
    pub async fn sqlite(
        pool: SqlitePool,
        roots: BTreeMap<String, PathBuf>,
    ) -> Result<Self, MigrateError> {
        SQLITE.run(&pool).await?;
        Ok(Self {
            store: Store::Sqlite(pool),
            roots,
            local_quotas: BTreeMap::new(),
            readers: writes::Readers::default(),
            reclaim: None,
            s3: None,
        })
    }

    /// Apply only Storage's PostgreSQL migrations to its dedicated database.
    ///
    /// # Errors
    ///
    /// Returns the migration failure without starting a registry.
    pub async fn postgres(
        pool: PgPool,
        roots: BTreeMap<String, PathBuf>,
    ) -> Result<Self, MigrateError> {
        POSTGRES.run(&pool).await?;
        Ok(Self {
            store: Store::Postgres(pool),
            roots,
            local_quotas: BTreeMap::new(),
            readers: writes::Readers::default(),
            reclaim: None,
            s3: None,
        })
    }

    /// Attach only the S3 namespaces covered by trusted deployment custody.
    #[must_use]
    pub fn with_s3(mut self, deployment: S3Deployment) -> Self {
        self.s3 = Some(deployment);
        self
    }

    /// Obtain durable bootstrap identities from this Storage history.
    ///
    /// # Errors
    /// Refuses a catalog that cannot durably record or recover these IDs.
    pub async fn installation(&self) -> Result<Installation, RegistryError> {
        self.store.installation().await
    }

    /// Get the current metadata for this ID without touching the filesystem.
    ///
    /// # Errors
    ///
    /// Returns `Missing` for an unregistered ID or a database failure.
    pub async fn location(&self, id: LocationId) -> Result<Location, RegistryError> {
        self.store.binding(id).await.map(Binding::location)
    }

    /// Conditionally change only the display name and edit revision.
    ///
    /// # Errors
    ///
    /// Refuses invalid names, duplicate names and stale or unknown edit targets.
    pub async fn rename(
        &self,
        id: LocationId,
        revision: LocationRevision,
        name: &str,
    ) -> Result<Location, RegistryError> {
        self.store.rename(id, revision, name_for_edit(name)?).await
    }

    /// Resolve only a managed local binding and return the pinned verified directory.
    /// Use the descriptor, never a second path lookup, for subsequent I/O.
    ///
    /// # Errors
    ///
    /// An unknown ID is `Missing`. A missing configuration or unreachable path
    /// is unavailable. A reached directory with a missing or different marker
    /// is `WrongRoot`. A remote binding is `Conflict`. This method never
    /// initializes a directory.
    pub async fn open(&self, id: LocationId) -> Result<File, RegistryError> {
        let binding = self.store.binding(id).await?;
        self.open_local(&binding).await
    }

    fn path(&self, key: &str) -> Result<PathBuf, RegistryError> {
        self.roots
            .get(key)
            .cloned()
            .ok_or_else(|| RegistryError::Unavailable(io::ErrorKind::NotFound.into()))
    }
}

fn name_for_edit(name: &str) -> Result<&str, RegistryError> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 80 || name.chars().any(char::is_control) {
        return Err(RegistryError::InvalidName);
    }
    Ok(name)
}
