use crate::binding::Binding;

use super::{OwnerId, StorageError};

/// Process-local proof wired only to the registered owning module.
///
/// ```compile_fail
/// use prism3d_contracts::storage::objects_v1::{OwnerAccess, OwnerId};
/// fn use_id_as_proof(access: &OwnerAccess, id: OwnerId) {
///     access.authorize(&id).unwrap();
/// }
/// ```
pub struct OwnerGrant(Binding);

/// The Storage adapter's verifier for one owner and release registration.
pub struct OwnerAccess {
    owner: OwnerId,
    binding: Binding,
}

/// Only the release entry point wires the matching pair to the owner and its
/// Storage port. Use the same durable owner ID after an ordinary restart but
/// issue a fresh pair. An independently created pair is not registered proof.
#[must_use]
pub fn bind_owner(owner: OwnerId) -> (OwnerGrant, OwnerAccess) {
    let binding = Binding::new();
    (OwnerGrant(binding.clone()), OwnerAccess { owner, binding })
}

impl OwnerAccess {
    /// Obtain the trusted owner namespace before any access to Storage state.
    ///
    /// # Errors
    /// Another owner's or another registration's grant returns `Forbidden`.
    pub fn authorize(&self, grant: &OwnerGrant) -> Result<OwnerId, StorageError> {
        if self.binding.matches(&grant.0) {
            Ok(self.owner)
        } else {
            Err(StorageError::Forbidden)
        }
    }
}
