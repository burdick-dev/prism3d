use prism3d_contracts::storage::objects_v1::LocationId;
use uuid::Uuid;

use super::store::Binding;
use super::{LocalRegistry, Location, RegistryError, name_for_edit, root};
use crate::RootMarkerId;

impl LocalRegistry {
    /// Register a new, existing empty directory by its deployment root key.
    ///
    /// # Errors
    ///
    /// Refuses unavailable, nonempty or already registered roots. Never adopts
    /// an existing marker. Interruption between filesystem publication and the
    /// database commit can leave a marker without a row; retries fail closed
    /// rather than adopt, overwrite or clean up that marker.
    pub async fn register(&self, root_key: &str, name: &str) -> Result<Location, RegistryError> {
        let binding = fresh_binding(Uuid::new_v4().into(), name_for_edit(name)?, root_key);
        self.store.register(&binding, self.path(root_key)?).await?;
        Ok(binding.location())
    }

    /// Initialize or reopen the same fresh, dedicated deployment root.
    ///
    /// Only trusted release composition may call this for an explicitly
    /// configured fresh destination. This neither chooses a default nor
    /// converts an existing Projects location to managed Storage.
    ///
    /// # Errors
    ///
    /// An unregistered directory must be empty. A registered ID reopens only
    /// for the exact original enrollment intent, with its saved marker present.
    /// If marker publication was interrupted before commit, no orphan marker
    /// will be adopted.
    pub async fn initialize_fresh_local(
        &self,
        id: LocationId,
        root_key: &str,
        name: &str,
    ) -> Result<Location, RegistryError> {
        let binding = fresh_binding(id, name_for_edit(name)?, root_key);
        let path = self.path(&binding.root_key)?;
        match self.store.register(&binding, path.clone()).await {
            Ok(()) => return Ok(binding.location()),
            Err(RegistryError::Conflict) => (),
            Err(error) => return Err(error),
        }
        // A successful concurrent (or unacknowledged) attempt may own this ID.
        // Match the original name, even if its display name was since edited.
        let saved = self.store.binding(binding.id.into()).await;
        let saved = match saved {
            Err(RegistryError::Missing) => return Err(RegistryError::Conflict),
            other => other?,
        };
        if saved.root_key != binding.root_key
            || saved.bucket_binding.is_some()
            || self.store.enrollment_name(saved.id).await?.as_deref() != Some(binding.name.as_str())
        {
            return Err(RegistryError::Conflict);
        }
        drop(root::open(path, RootMarkerId(saved.marker)).await?);
        Ok(saved.location())
    }

    pub(super) async fn probe_local(&self, id: LocationId) -> Result<(), RegistryError> {
        let binding = self.store.binding(id).await?;
        drop(self.open_local(&binding).await?);
        Ok(())
    }

    pub(super) async fn open_local(
        &self,
        binding: &Binding,
    ) -> Result<std::fs::File, RegistryError> {
        if binding.bucket_binding.is_some() {
            return Err(RegistryError::Conflict);
        }
        let path = self.path(&binding.root_key)?;
        root::open(path, RootMarkerId(binding.marker)).await
    }
}

fn fresh_binding(id: LocationId, name: &str, root_key: &str) -> Binding {
    Binding::local(id, name, root_key, RootMarkerId(Uuid::new_v4()))
}
