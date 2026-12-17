mod store;
mod vault;

use axum::Json;
use axum::extract::State;
use axum::extract::rejection::JsonRejection;
use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::storage::{Bucket, Destination, DestinationId, Storage};
use super::{ApiError, Library};
use crate::Profile;

use store::{External, Snapshot};
pub(super) use store::{bind, lock, read};
use vault::CredentialPair;
pub(crate) use vault::StorageKey;

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum Mode {
    Bundled,
    External,
    Managed,
    Unavailable,
}

#[derive(Serialize)]
pub(super) struct Settings {
    mode: Mode,
    can_configure: bool,
    destination_locked: bool,
    revision: Uuid,
    external: Option<Destination>,
    has_credentials: bool,
}

#[derive(Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Update {
    Bundled {
        revision: String,
    },
    External {
        revision: String,
        #[serde(deserialize_with = "Deserialize::deserialize")]
        endpoint: Option<String>,
        bucket: String,
        region: String,
        access_key_id: String,
        secret_access_key: String,
    },
}

impl Snapshot {
    fn allowed(&self, id: DestinationId) -> bool {
        self.bound_destination
            .as_deref()
            .is_none_or(|bound| bound == id)
    }

    pub(in crate::library) fn destination(&self, storage: &Storage) -> Option<DestinationId> {
        match (storage, &self.external) {
            (Storage::Bundled(_), Some(saved)) => Some(saved.destination.id("external")),
            _ => storage.deployment_bucket().map(|bucket| bucket.id),
        }
        .filter(|id| self.allowed(*id))
    }

    pub(in crate::library) fn configured(&self, state: &Library) -> bool {
        self.destination(&state.storage).is_some()
            && match (&state.storage, &self.external) {
                (Storage::Bundled(_), Some(saved)) => {
                    open(state.storage_key.as_ref(), saved).is_some()
                }
                _ => true,
            }
    }

    pub(in crate::library) fn bucket(&self, state: &Library) -> Result<Bucket, ApiError> {
        if self.destination(&state.storage).is_some() {
            if let (Storage::Bundled(_), Some(saved)) = (&state.storage, &self.external) {
                let pair = open(state.storage_key.as_ref(), saved)
                    .ok_or_else(|| ApiError::storage("read storage settings credentials"))?;
                return Ok(external_bucket(&saved.destination, pair));
            }
            if let Some(bucket) = state.storage.deployment_bucket() {
                return Ok(bucket.clone());
            }
        }
        Err(ApiError::storage("resolve project destination"))
    }

    fn settings(self, state: &Library) -> Settings {
        let configured = self.configured(state);
        let (mode, external, has_credentials) = match (&state.storage, self.external) {
            (Storage::Bundled(_), Some(saved)) => {
                (Mode::External, Some(saved.destination), configured)
            }
            (Storage::Bundled(_), None) if configured => (Mode::Bundled, None, false),
            (Storage::Configured(_), _) if configured => (Mode::Managed, None, false),
            _ => (Mode::Unavailable, None, false),
        };
        Settings {
            mode,
            external,
            has_credentials,
            can_configure: matches!(state.storage, Storage::Bundled(_))
                && state.storage_key.is_some(),
            revision: self.revision,
            destination_locked: self.destination_locked,
        }
    }

    fn validate(&self, revision: &str, destination: Option<&Destination>) -> Result<(), ApiError> {
        if self.revision.to_string() != revision {
            return Err(ApiError(
                StatusCode::CONFLICT,
                "Project storage settings changed. Reload them and try again.",
            ));
        }
        if self.destination_locked && self.external.as_ref().map(|x| &x.destination) != destination
        {
            return Err(ApiError(
                StatusCode::CONFLICT,
                "The Project storage destination cannot change after the first import.",
            ));
        }
        Ok(())
    }
}

pub(super) async fn get(
    State(state): State<Library>,
    _: Profile,
) -> Result<Json<Settings>, ApiError> {
    Ok(Json(read(&state.pool).await?.settings(&state)))
}

pub(super) async fn put(
    State(state): State<Library>,
    _: Profile,
    body: Result<Json<Update>, JsonRejection>,
) -> Result<Json<Settings>, ApiError> {
    if !matches!(state.storage, Storage::Bundled(_)) {
        return Err(ApiError(
            StatusCode::FORBIDDEN,
            "Project storage is managed by the deployment.",
        ));
    }
    let key = state.storage_key.as_ref().ok_or(ApiError(
        StatusCode::FORBIDDEN,
        "Project storage settings need an encryption key on the server.",
    ))?;
    let Json(update) =
        body.map_err(|error| ApiError(error.status(), "Send valid storage settings JSON."))?;
    let before = read(&state.pool).await?;
    let (revision, replacement) = prepare(update, key, &before).await?;
    if replacement.is_none() && state.storage.deployment_bucket().is_none() {
        return Err(ApiError::invalid("Bundled Project storage is unavailable."));
    }
    let mut tx = state.pool.begin().await?;
    let mut current = lock(&mut tx).await?;
    current.validate(&revision, replacement.as_ref().map(|x| &x.destination))?;
    current.revision = Uuid::new_v4();
    current.external = replacement;
    store::replace(&mut tx, &current).await?;
    tx.commit().await?;
    Ok(Json(current.settings(&state)))
}

async fn prepare(
    update: Update,
    key: &StorageKey,
    before: &Snapshot,
) -> Result<(String, Option<External>), ApiError> {
    match update {
        Update::Bundled { revision } => {
            before.validate(&revision, None)?;
            Ok((revision, None))
        }
        Update::External {
            revision,
            endpoint,
            bucket,
            region,
            access_key_id,
            secret_access_key,
        } => {
            let destination = Destination {
                endpoint,
                bucket,
                region,
            }
            .normalized()
            .ok_or_else(|| {
                ApiError::invalid("Enter a valid S3 endpoint origin, bucket, and region.")
            })?;
            before.validate(&revision, Some(&destination))?;
            let pair = CredentialPair {
                access_key_id,
                secret_access_key,
            };
            if !pair.valid() {
                return Err(ApiError::invalid("Enter an S3 access key and secret key."));
            }
            let credentials = key
                .seal(&destination, &pair)
                .ok_or_else(|| ApiError::internal("encrypt storage settings credentials"))?;
            if !external_bucket(&destination, pair).head().await {
                return Err(ApiError::invalid(
                    "Could not verify the S3 bucket. Check the endpoint, bucket, region, and credentials.",
                ));
            }
            Ok((
                revision,
                Some(External {
                    destination,
                    credentials,
                }),
            ))
        }
    }
}

fn open(key: Option<&StorageKey>, saved: &External) -> Option<CredentialPair> {
    key?.open(&saved.destination, &saved.credentials)
}

fn external_bucket(destination: &Destination, pair: CredentialPair) -> Bucket {
    Bucket::new(
        destination,
        pair.access_key_id,
        pair.secret_access_key,
        "external",
    )
}
