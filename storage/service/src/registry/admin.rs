use prism3d_contracts::host::identity_v1::{Action, Admission, Caller, Identity, IdentityError};
use prism3d_contracts::storage::objects_v1::{LocationId, StorageError};

use super::{LocalRegistry, Location, LocationRevision, RegistryError};

/// Location management bound by trusted composition to the Storage Host audience.
///
/// This handle grants no access to private objects or deployment bindings. It
/// asks Host about the current caller on each operation and saves no decisions.
pub struct Admin<'a> {
    pub(super) registry: &'a LocalRegistry,
    identity: &'a dyn Identity,
}

/// A refused or unconfirmed admin operation, without backend or binding details.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum AdminError {
    #[error("storage administration is forbidden")]
    Forbidden,
    #[error("cannot verify storage administration or reach the location")]
    Unavailable,
    #[error("a location name must have 1–80 non-control characters")]
    InvalidName,
    #[error("invalid storage quota or warning threshold")]
    InvalidLimit,
    #[error("location not registered")]
    Missing,
    #[error("the location edit conflicts with current registry or root state")]
    Conflict,
    #[error("local storage root identity not verified")]
    WrongRoot,
    #[error("cannot confirm local registry operation")]
    Uncertain,
    #[error(transparent)]
    Storage(#[from] StorageError),
}

impl LocalRegistry {
    /// Bind a location administration handle to the release-supplied Host Identity.
    ///
    /// Only trusted release composition chooses the Identity adapter; it must be
    /// bound to the Storage caller audience, not supplied by the request.
    #[must_use]
    pub fn admin<'a>(&'a self, identity: &'a dyn Identity) -> Admin<'a> {
        Admin {
            registry: self,
            identity,
        }
    }
}

impl Admin<'_> {
    /// Register an existing empty directory selected by a deployment root key.
    ///
    /// # Errors
    ///
    /// Refuses unauthorized callers, unconfigured or unusable roots, and
    /// invalid or conflicting names. An interrupted enrollment can leave a
    /// marker without a registered location; a retry does not adopt it.
    pub async fn register_local(
        &self,
        caller: &Caller,
        root_key: &str,
        name: &str,
    ) -> Result<Location, AdminError> {
        self.authorize(caller).await?;
        Ok(self.registry.register(root_key, name).await?)
    }

    /// Change a location's display name if its observed revision still matches.
    ///
    /// # Errors
    ///
    /// Refuses unauthorized callers, invalid names, and missing or conflicting
    /// edits. Returns `Uncertain` if the registry cannot confirm the outcome.
    pub async fn rename_location(
        &self,
        caller: &Caller,
        id: LocationId,
        revision: LocationRevision,
        name: &str,
    ) -> Result<Location, AdminError> {
        self.authorize(caller).await?;
        Ok(self.registry.rename(id, revision, name).await?)
    }

    /// Check that the saved local root can be reached and its identity verified.
    ///
    /// Success carries no directory handle, root key, path, or object content.
    ///
    /// # Errors
    ///
    /// Refuses unauthorized callers; distinguishes a missing location, an
    /// unavailable root, and a reached directory whose marker cannot be verified.
    pub async fn probe_local(&self, caller: &Caller, id: LocationId) -> Result<(), AdminError> {
        self.authorize(caller).await?;
        self.registry.probe_local(id).await?;
        Ok(())
    }

    /// Check current Host authorization before inspecting any operation inputs.
    /// Success is a point-in-time decision, not a lease through I/O or commit.
    pub(super) async fn authorize(&self, caller: &Caller) -> Result<(), AdminError> {
        match self.identity.authorize(caller, Action::Administer).await {
            Ok(Admission::Profile(_)) => Ok(()),
            Ok(Admission::Guest) | Err(IdentityError::NotAdmitted | IdentityError::Forbidden) => {
                Err(AdminError::Forbidden)
            }
            Err(IdentityError::Unavailable) => Err(AdminError::Unavailable),
        }
    }
}

impl From<RegistryError> for AdminError {
    fn from(error: RegistryError) -> Self {
        // Raw driver and filesystem errors belong to the registry, not the
        // location administration response.
        match error {
            RegistryError::InvalidName => Self::InvalidName,
            RegistryError::Missing => Self::Missing,
            RegistryError::Conflict => Self::Conflict,
            RegistryError::Unavailable(_) | RegistryError::Worker(_) => Self::Unavailable,
            RegistryError::WrongRoot(_) => Self::WrongRoot,
            RegistryError::Database(_) => Self::Uncertain,
        }
    }
}
