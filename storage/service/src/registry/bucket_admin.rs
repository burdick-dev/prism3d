use prism3d_contracts::host::identity_v1::Caller;
use prism3d_contracts::storage::objects_v1::{LocationId, StorageError};
use uuid::Uuid;

use super::store::Binding;
use super::{
    Admin, AdminError, BucketCredentials, Location, LocationRevision, S3Deployment, name_for_edit,
};
use crate::s3::PutFailure;

impl Admin<'_> {
    /// Enroll a fresh dedicated namespace using only a deployment-approved key.
    ///
    /// # Errors
    ///
    /// Refuses authorization, unavailable custody, duplicate bindings and
    /// any nonempty or previously marked bucket. Ambiguous enrollment stays
    /// pending and cannot be used or implicitly adopted.
    pub async fn enroll_bucket(
        &self,
        caller: &Caller,
        key: &str,
        name: &str,
        credentials: BucketCredentials,
    ) -> Result<Location, AdminError> {
        self.authorize(caller).await?;
        let name = name_for_edit(name)?;
        let deployment = self.deployment()?;
        let configured = deployment.configured(key)?;
        let mut binding = Binding {
            id: Uuid::new_v4(),
            name: name.into(),
            revision: Uuid::new_v4(),
            root_key: key.into(),
            marker: Uuid::new_v4(),
            bucket_binding: Some(configured.fingerprint().to_vec()),
            bucket_credentials: None,
            bucket_ready: false,
            limits: Default::default(),
        };
        let bucket = configured.bind(&binding, &credentials)?;
        binding.bucket_credentials = Some(deployment.seal(&binding, &credentials)?);
        self.registry.store.claim_bucket(&binding).await?;
        match bucket.enroll().await {
            Ok(()) => (),
            Err(PutFailure::BeforePut(error)) => {
                self.registry.store.cancel_bucket_claim(&binding).await?;
                return Err(error.into());
            }
            Err(PutFailure::AfterAttempt(error)) => return Err(error.into()),
        }
        self.authorize(caller).await?;
        Ok(self.registry.store.confirm_bucket(&binding).await?)
    }

    /// Probe the saved protected namespace without returning credentials or addresses.
    ///
    /// # Errors
    ///
    /// Refuses unauthorized callers, missing or unresolved bindings and
    /// unavailable or wrong buckets.
    pub async fn probe_bucket(&self, caller: &Caller, id: LocationId) -> Result<(), AdminError> {
        self.authorize(caller).await?;
        let binding = self.registry.store.binding(id).await?;
        require_ready(&binding)?;
        let probe = self.deployment()?.open(&binding).await;
        self.authorize(caller).await?;
        probe?;
        Ok(())
    }

    /// Rotate credentials only after the new pair verifies the same enrolled marker.
    ///
    /// # Errors
    ///
    /// Refuses unauthorized callers, stale edits, unavailable custody or
    /// evidence that cannot establish the original enrolled namespace.
    pub async fn rotate_bucket(
        &self,
        caller: &Caller,
        id: LocationId,
        revision: LocationRevision,
        credentials: BucketCredentials,
    ) -> Result<Location, AdminError> {
        self.authorize(caller).await?;
        let binding = self.registry.store.binding(id).await?;
        require_ready(&binding)?;
        if binding.revision != revision.0 {
            return Err(AdminError::Conflict);
        }
        let deployment = self.deployment()?;
        let configured = deployment.configured(&binding.root_key)?;
        let bucket = configured.bind(&binding, &credentials)?;
        bucket.verify().await?;
        let ciphertext = deployment.seal(&binding, &credentials)?;
        self.authorize(caller).await?;
        Ok(self
            .registry
            .store
            .rotate_bucket(&binding, ciphertext)
            .await?)
    }

    fn deployment(&self) -> Result<&S3Deployment, StorageError> {
        self.registry.s3.as_ref().ok_or(StorageError::Unavailable)
    }
}

fn require_ready(binding: &Binding) -> Result<(), AdminError> {
    if binding.bucket_binding.is_none() {
        return Err(AdminError::Conflict);
    }
    if !binding.bucket_ready {
        return Err(StorageError::Uncertain.into());
    }
    Ok(())
}
