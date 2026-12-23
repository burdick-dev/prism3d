//! The bundle's Production queue and input preparation journal. It owns
//! neither file access nor machine sessions and does not dispatch.

mod store;

use std::collections::HashMap;
use std::sync::Arc;

use prism3d_contracts::host::identity_v1::{Action, Admission, Caller, Identity, IdentityError};
use prism3d_contracts::host::production_access_v1::{
    ProductionAccessError, ProductionAccessGrant, ProductionSubmitters, SubmitterStatus,
};

pub use store::{Entry, PreparationError, RequestInputRecovery, StartError, Store};

/// Failure to read the queue with current viewer and submitter authority.
#[derive(Debug, thiserror::Error)]
pub enum ReadError {
    #[error(transparent)]
    Viewer(#[from] IdentityError),
    #[error("the stored queue could not be read")]
    Database(#[from] sqlx::Error),
    #[error("the submitter's current access could not be verified")]
    Submitter(#[from] ProductionAccessError),
}

/// The installed queue and its scoped Host ports. Caller issuance stays at
/// trusted release ingress; this module never opens headers or a Host pool.
pub struct Queue {
    store: Store,
    identity: Arc<dyn Identity>,
    submitters: Arc<dyn ProductionSubmitters>,
    grant: ProductionAccessGrant,
}

impl Queue {
    /// Connect the Production store to its audience of the Host's read ports.
    #[must_use]
    pub fn new(
        store: Store,
        identity: Arc<dyn Identity>,
        submitters: Arc<dyn ProductionSubmitters>,
        grant: ProductionAccessGrant,
    ) -> Self {
        Self {
            store,
            identity,
            submitters,
            grant,
        }
    }

    /// Return a page of operational fields after the supplied queue position.
    ///
    /// # Errors
    /// Refuses invalid or revoked viewers and returns no partial page if any
    /// required owner cannot verify its part of the result.
    pub async fn list(&self, caller: &Caller, after: i64) -> Result<Vec<Entry>, ReadError> {
        self.authorize(caller).await?;
        let mut entries = Vec::new();
        let mut statuses = HashMap::new();
        for (submitter, mut entry) in self.store.page(after).await? {
            let key = (submitter.profile, submitter.revision);
            let held = match statuses.get(&key) {
                Some(&held) => held,
                None => {
                    let status = self
                        .submitters
                        .submitter_status(&self.grant, submitter)
                        .await?;
                    let held = status == SubmitterStatus::Held;
                    statuses.insert(key, held);
                    held
                }
            };
            entry.access_hold = held;
            entries.push(entry);
        }
        // The separate read may have waited for a peer. Do not disclose the
        // page if the original viewer lost admission during that time.
        self.authorize(caller).await?;
        Ok(entries)
    }

    async fn authorize(&self, caller: &Caller) -> Result<(), IdentityError> {
        match self
            .identity
            .authorize(caller, Action::ViewProduction)
            .await?
        {
            Admission::Profile(_) => Ok(()),
            Admission::Guest => Err(IdentityError::Forbidden),
        }
    }
}
