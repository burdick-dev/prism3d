use std::sync::Arc;

use prism3d_contracts::host::identity_v1::{Caller, Identity};
use prism3d_contracts::storage::objects_v1::{LocationId, StorageError};
use uuid::Uuid;

use super::{
    Admin, AdminError, BucketCredentials, LocalRegistry, Location, LocationRevision, RegistryError,
};
use crate::s3::{Destination, S3Transport};

/// Non-secret address of a deployment-approved bucket, not a credential.
pub struct BucketAddress {
    /// Omit the endpoint to select a matching standard Amazon S3 slot.
    pub endpoint: Option<String>,
    pub region: String,
    pub bucket: String,
}

/// The presentation metadata of an enrolled destination.
pub enum LocationKind {
    Local { root_key: String },
    Bucket { address: Option<BucketAddress> },
}

/// A non-secret location projection for release settings. Not proof of availability.
pub struct LocationDetails {
    pub location: Location,
    pub kind: LocationKind,
    /// Deployment still supplies matching configuration; not a health probe.
    pub configured: bool,
}

/// A release-wired metadata and Admin capability with no raw storage handles.
#[derive(Clone)]
pub struct Locations(Arc<LocalRegistry>);

impl LocalRegistry {
    /// Share just the destination administration and metadata surface.
    #[must_use]
    pub fn locations(self: &Arc<Self>) -> Locations {
        Locations(self.clone())
    }
}

impl Locations {
    /// Bind this capability to the Host decision for the current request.
    #[must_use]
    pub fn admin<'a>(&'a self, identity: &'a dyn Identity) -> Admin<'a> {
        self.0.admin(identity)
    }

    /// Resolve one enrolled location, not its credentials, path or availability.
    ///
    /// # Errors
    /// Returns a registry failure if the location cannot be resolved.
    pub async fn details(&self, id: LocationId) -> Result<LocationDetails, RegistryError> {
        let binding = self.0.store.binding(id).await?;
        let kind = match binding.bucket_binding.as_deref() {
            None => LocationKind::Local {
                root_key: binding.root_key.clone(),
            },
            Some(fingerprint) => {
                let address = self
                    .0
                    .s3
                    .as_ref()
                    .and_then(|deployment| deployment.configured(&binding.root_key).ok())
                    .filter(|configured| configured.fingerprint() == fingerprint)
                    .map(|configured| configured.address().into());
                LocationKind::Bucket { address }
            }
        };
        let configured = match &kind {
            LocationKind::Local { root_key } => self.0.roots.contains_key(root_key),
            LocationKind::Bucket { address } => binding.bucket_ready && address.is_some(),
        };
        Ok(LocationDetails {
            location: binding.location(),
            kind,
            configured,
        })
    }

    /// Location IDs the owner can select; pending enrollments are not usable.
    ///
    /// # Errors
    /// Returns a registry failure without falling back to deployment defaults.
    pub async fn enrolled(&self) -> Result<Vec<Location>, RegistryError> {
        self.0.store.enrolled_locations().await
    }

    /// Whether the release supplied an S3 deployment catalog.
    #[must_use]
    pub fn can_enroll_bucket(&self) -> bool {
        self.0.s3.is_some()
    }
}

impl From<&Destination> for BucketAddress {
    fn from(address: &Destination) -> Self {
        Self {
            endpoint: Some(address.endpoint().to_owned()),
            region: address.region().to_owned(),
            bucket: address.bucket().to_owned(),
        }
    }
}

impl From<LocationRevision> for Uuid {
    fn from(revision: LocationRevision) -> Self {
        revision.0
    }
}

impl Admin<'_> {
    /// Enroll only a uniquely matching approved deployment slot. The address
    /// itself never constructs a client or confers custody.
    ///
    /// # Errors
    /// Refuses unapproved, ambiguous, unavailable or unauthorized enrollment.
    pub async fn enroll_address(
        &self,
        caller: &Caller,
        address: &BucketAddress,
        name: &str,
        credentials: BucketCredentials,
    ) -> Result<Location, AdminError> {
        self.authorize(caller).await?;
        let candidate = address
            .endpoint
            .as_deref()
            .map(|endpoint| {
                Destination::new(
                    endpoint,
                    &address.region,
                    &address.bucket,
                    S3Transport::TrustedPrivateHttp,
                )
            })
            .transpose()?;
        let deployment = self.registry.s3.as_ref().ok_or(StorageError::Unavailable)?;
        let key = deployment.unique_key(|configured| match &candidate {
            Some(candidate) => configured == candidate,
            None => matches_amazon_slot(configured, address),
        })?;
        self.enroll_bucket(caller, key, name, credentials).await
    }

    /// Remove an empty enrollment after its product binding has been checked
    /// under the product writer fence. Never deletes files or bucket markers.
    ///
    /// # Errors
    /// Refuses unauthorized, stale or busy locations. A retained write (even a
    /// released one) keeps its location evidence until Storage can reclaim it.
    pub async fn remove_empty(
        &self,
        caller: &Caller,
        location: Location,
    ) -> Result<(), AdminError> {
        self.authorize(caller).await?;
        self.registry.store.remove_empty(location).await?;
        Ok(())
    }
}

fn matches_amazon_slot(configured: &Destination, requested: &BucketAddress) -> bool {
    let region = configured.region();
    if region != requested.region || configured.bucket() != requested.bucket {
        return false;
    }
    // The global origin is also used for us-east-1. A custom S3-compatible
    // origin with the same region and bucket still needs an explicit endpoint.
    let endpoint = configured.endpoint();
    match region {
        "aws-global" => endpoint == "https://s3.amazonaws.com",
        "us-east-1" if endpoint == "https://s3.amazonaws.com" => true,
        _ => endpoint == format!("https://s3.{region}.amazonaws.com"),
    }
}
