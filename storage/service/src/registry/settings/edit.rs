use prism3d_contracts::host::identity_v1::Caller;
use prism3d_contracts::storage::warnings_v1::Threshold;
use serde::Deserialize;
use uuid::Uuid;

use super::policy::PolicyChange;
use super::{Error, Warning, count};
use crate::registry::{
    Admin, BucketAddress, BucketCredentials, CapacityEdit, LocationRevision, PolicyVersion,
};

/// A single Settings action. Never log or echo a command: credentials are
/// write-only, and omitted fields must not implicitly clear existing settings.
#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum Update {
    AddFilesystem {
        name: String,
        root: String,
    },
    AddS3 {
        name: String,
        #[serde(deserialize_with = "Deserialize::deserialize")]
        endpoint: Option<String>,
        bucket: String,
        region: String,
        access_key_id: String,
        secret_access_key: String,
    },
    Rotate {
        id: Uuid,
        revision: Uuid,
        access_key_id: String,
        secret_access_key: String,
    },
    Rename {
        id: Uuid,
        revision: Uuid,
        name: String,
    },
    Remove {
        id: Uuid,
        revision: Uuid,
    },
    Suggest {
        id: Uuid,
        revision: Uuid,
    },
    Quota {
        id: Uuid,
        revision: Uuid,
        #[serde(deserialize_with = "Deserialize::deserialize")]
        bytes: Option<String>,
    },
    Warning {
        id: Uuid,
        revision: Uuid,
        warning: Warning,
    },
    SavePolicy(PolicyChange),
    RemovePolicy {
        id: Uuid,
        revision: Uuid,
    },
}

impl Update {
    pub(super) async fn apply(self, admin: &Admin<'_>, caller: &Caller) -> Result<(), Error> {
        admin.authorize(caller).await?;
        match self {
            Self::AddFilesystem { name, root } => {
                if !super::overview::safe_key(&root) {
                    return Err(Error::Invalid);
                }
                admin.register_local(caller, &root, &name).await?;
            }
            Self::AddS3 {
                name,
                endpoint,
                bucket,
                region,
                access_key_id,
                secret_access_key,
            } => {
                let address = BucketAddress {
                    endpoint,
                    bucket,
                    region,
                };
                let pair = credentials(access_key_id, secret_access_key)?;
                admin.enroll_address(caller, &address, &name, pair).await?;
            }
            Self::Rotate {
                id,
                revision,
                access_key_id,
                secret_access_key,
            } => {
                let pair = credentials(access_key_id, secret_access_key)?;
                admin
                    .rotate_bucket(caller, id.into(), LocationRevision(revision), pair)
                    .await?;
            }
            Self::Rename { id, revision, name } => {
                admin
                    .rename_location(caller, id.into(), LocationRevision(revision), &name)
                    .await?;
            }
            Self::Remove { id, revision } => remove(admin, caller, id, revision).await?,
            Self::Suggest { id, revision } => suggest(admin, caller, id, revision).await?,
            Self::Quota {
                id,
                revision,
                bytes,
            } => {
                let edit = CapacityEdit::QuotaBytes(bytes.as_deref().map(count).transpose()?);
                admin
                    .edit_capacity(caller, id.into(), LocationRevision(revision), edit)
                    .await?;
            }
            Self::Warning {
                id,
                revision,
                warning,
            } => {
                let edit = CapacityEdit::Warning(warning.try_into()?);
                admin
                    .edit_capacity(caller, id.into(), LocationRevision(revision), edit)
                    .await?;
            }
            Self::SavePolicy(change) => change.save(admin, caller).await?,
            Self::RemovePolicy { id, revision } => {
                admin
                    .remove_policy(caller, PolicyVersion { id, revision })
                    .await?;
            }
        }
        Ok(())
    }
}

async fn remove(admin: &Admin<'_>, caller: &Caller, id: Uuid, revision: Uuid) -> Result<(), Error> {
    let location = admin.registry.location(id.into()).await?;
    if location.revision != LocationRevision(revision) {
        return Err(Error::Conflict);
    }
    admin.remove_empty(caller, location).await?;
    Ok(())
}

async fn suggest(
    admin: &Admin<'_>,
    caller: &Caller,
    id: Uuid,
    revision: Uuid,
) -> Result<(), Error> {
    let verified = admin.capacity_settings(caller, id.into()).await?;
    verified
        .capacity
        .map_err(crate::registry::AdminError::from)?;
    admin
        .registry
        .store
        .suggest(id, revision, verified.revision)
        .await?;
    Ok(())
}

fn credentials(access: String, secret: String) -> Result<BucketCredentials, Error> {
    let Ok(pair) = BucketCredentials::new(access, secret) else {
        return Err(Error::Invalid);
    };
    Ok(pair)
}

impl TryFrom<Warning> for Threshold {
    type Error = Error;

    fn try_from(warning: Warning) -> Result<Self, Error> {
        Ok(match warning {
            Warning::Off {} => Self::Off,
            Warning::Bytes { value } => Self::RemainingBytes(count(&value)?),
            Warning::Percent { value } => Self::RemainingPercent(value),
        })
    }
}
