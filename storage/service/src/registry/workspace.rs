//! The managed native namespace is separate from immutable managed objects.

mod local;
mod remote;
#[cfg(test)]
mod tests;

use std::sync::Arc;

use prism3d_contracts::storage::objects_v1::{LocationId, StorageError};

use super::{LocalRegistry, RegistryError, root};
use crate::RootMarkerId;

pub use local::{
    LocalWorkspace, OpenWorkspaceError, PENDING_FILE_PREFIX, WorkspaceDirectory, WorkspaceMode,
    publish_new_file,
};
pub use remote::{RemoteEntry, RemoteManifest, RemoteWorkspace};

/// Release-wired access to only the native `Projects/` namespace.
///
/// Projects authorizes each operation against its own project binding and
/// membership records. This capability grants no immutable objects or
/// location administration, and must not be wired to other modules.
#[derive(Clone)]
pub struct ProjectsWorkspace(Arc<LocalRegistry>);

/// A registered native namespace, with no raw root descriptor or client.
pub enum Workspace {
    /// Native filesystem access, verified at the time of each open.
    Local(LocalWorkspace),
    /// Native S3 access, scoped to keys below `Projects/`.
    Remote(RemoteWorkspace),
}

impl LocalRegistry {
    /// Give the Projects owner its workspace-only capability at composition.
    #[must_use]
    pub fn projects_workspace(self: &Arc<Self>) -> ProjectsWorkspace {
        ProjectsWorkspace(Arc::clone(self))
    }
}

impl ProjectsWorkspace {
    /// Resolve the exact bound location without following the current default.
    ///
    /// # Errors
    ///
    /// Refuses missing or unavailable bindings and any Remote destination
    /// whose registered identity cannot be verified.
    pub async fn at(&self, location: LocationId) -> Result<Workspace, StorageError> {
        let binding = self
            .0
            .store
            .binding(location)
            .await
            .map_err(binding_error)?;
        if binding.bucket_binding.is_some() {
            let deployment = self.0.s3.as_ref().ok_or(StorageError::Unavailable)?;
            let remote = deployment.open(&binding).await?;
            return Ok(Workspace::Remote(RemoteWorkspace::new(remote)));
        }
        Ok(Workspace::Local(LocalWorkspace::new(
            self.0.path(&binding.root_key).map_err(binding_error)?,
            root::MARKER,
            RootMarkerId(binding.marker),
        )))
    }
}

fn binding_error(error: RegistryError) -> StorageError {
    tracing::warn!(%error, "cannot resolve Projects workspace binding");
    match error {
        RegistryError::Missing => StorageError::Missing,
        RegistryError::WrongRoot(_) => StorageError::WrongRoot,
        RegistryError::Unavailable(_) | RegistryError::Worker(_) => StorageError::Unavailable,
        RegistryError::InvalidName | RegistryError::Conflict | RegistryError::Database(_) => {
            StorageError::Uncertain
        }
    }
}
