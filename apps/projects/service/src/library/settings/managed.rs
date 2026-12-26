use std::future::{Future, ready};
use std::pin::Pin;

use axum::{Json, extract::State, http::StatusCode};
use futures_util::{StreamExt, TryStreamExt, stream};
use prism3d_contracts::host::identity_v1::{
    Action, Admission, AdmissionTarget, Caller, CallerAudience, Identity, IdentityError,
    bind_caller_audience,
};
use prism3d_contracts::storage::objects_v1::StorageError;
use prism3d_storage::registry::{
    Admin, AdminError, BucketAddress, BucketCredentials, Location, LocationKind, Locations,
    RegistryError,
};
use uuid::Uuid;

use super::edit::Update;
use super::{ApiError, Library, Settings, conflict, store};
use crate::database::Transaction;
use crate::library::StorageSettingsAdmin;

// The private release proxy checks the session before forwarding the request.
// Only the Admin middleware can construct this request-local role evidence.
// This is point-in-time Settings admission, never execution/session authority.
pub(super) struct ProxyIdentity(pub(super) CallerAudience);

type Decision<'a> = Pin<Box<dyn Future<Output = Result<Admission, IdentityError>> + Send + 'a>>;

impl Identity for ProxyIdentity {
    fn admit<'a>(&'a self, caller: &'a Caller, _: AdmissionTarget) -> Decision<'a> {
        let result = self
            .0
            .evidence::<StorageSettingsAdmin>(caller)
            .map(|grant| Admission::Profile(grant.0.0.into()));
        Box::pin(ready(result))
    }

    fn authorize<'a>(&'a self, caller: &'a Caller, action: Action) -> Decision<'a> {
        if action == Action::Administer {
            return self.admit(caller, AdmissionTarget::Profile);
        }
        Box::pin(ready(Err(IdentityError::Forbidden)))
    }
}

pub(super) async fn put(
    state: &Library,
    admission: StorageSettingsAdmin,
    update: Update,
) -> Result<Json<Settings>, ApiError> {
    save(state, admission, update).await?;
    super::get(State(state.clone()), admission.0).await
}

pub(super) async fn save(
    state: &Library,
    admission: StorageSettingsAdmin,
    update: Update,
) -> Result<(), ApiError> {
    let locations = state
        .managed_storage
        .as_ref()
        .and_then(|storage| storage.locations())
        .ok_or_else(|| ApiError::storage("resolve Storage administration"))?;
    let (issuer, audience) = bind_caller_audience();
    let caller = issuer.issue(admission);
    let identity = ProxyIdentity(audience);
    let mut tx = store::begin_edit(&state.pool, matches!(update, Update::Remove { .. })).await?;
    let mut snapshot = store::lock(&mut tx).await?;
    let enrolled = reconcile(state, locations, &mut tx, &mut snapshot).await?;
    if snapshot.revision != update.revision() {
        tx.commit().await?;
        return Err(conflict());
    }
    let settings = SettingsEdit {
        state,
        enrolled,
        admin: locations.admin(&identity),
        caller,
    };
    tokio::time::timeout(
        super::PROBE_TIMEOUT,
        settings.apply(&mut tx, &mut snapshot, update),
    )
    .await
    .map_err(ApiError::storage_cause(
        "time out editing enrolled destination",
    ))??;
    snapshot.revision = Uuid::new_v4();
    store::replace(&mut tx, &snapshot).await?;
    tx.commit().await?;
    Ok(())
}

pub(super) async fn sync(state: &Library, locations: &Locations) -> Result<(), ApiError> {
    let mut tx = state.pool.begin().await?;
    let mut settings = store::lock(&mut tx).await?;
    reconcile(state, locations, &mut tx, &mut settings).await?;
    tx.commit().await?;
    Ok(())
}

/// Reconcile interrupted edits before publishing or accepting a Settings
/// revision. Use this same Storage snapshot as the precondition for edits.
pub(super) async fn reconcile(
    state: &Library,
    locations: &Locations,
    tx: &mut Transaction<'_>,
    settings: &mut store::Snapshot,
) -> Result<Vec<Location>, ApiError> {
    let enrolled = locations.enrolled().await.map_err(registry_error)?;
    let pruned = store::prune_destinations(tx, &enrolled, |id| is_initial(state, id)).await?;
    let projected = store::project_destinations(tx, &enrolled).await?;
    if pruned || projected {
        settings.revision = Uuid::new_v4();
        store::replace(tx, settings).await?;
    }
    Ok(enrolled)
}

fn is_initial(state: &Library, id: Uuid) -> bool {
    state
        .managed_storage
        .as_ref()
        .is_some_and(|storage| storage.is_initial(id.into()))
}

pub(super) async fn picker(
    locations: &Locations,
    registry: store::Registry,
) -> Result<serde_json::Value, ApiError> {
    let default = registry.settings.default_id;
    let entries: Vec<_> = stream::iter(registry.locations)
        .map(|location| async move {
            let (kind, configured) = match locations.details(location.id.into()).await {
                Ok(details) => {
                    let kind = match details.kind {
                        LocationKind::Local { .. } => "filesystem",
                        LocationKind::Bucket { .. } => "external",
                    };
                    (kind, details.configured)
                }
                Err(RegistryError::Missing) => ("managed", false),
                Err(error) => return Err(registry_error(error)),
            };
            Ok(serde_json::json!({
                "id": location.id, "name": location.name, "kind": kind,
                "is_default": default == Some(location.id), "available": configured,
            }))
        })
        .buffered(4)
        .try_collect()
        .await?;
    Ok(serde_json::json!({ "locations": entries }))
}

struct SettingsEdit<'a> {
    state: &'a Library,
    enrolled: Vec<Location>,
    admin: Admin<'a>,
    caller: Caller,
}

impl SettingsEdit<'_> {
    async fn apply(
        self,
        tx: &mut Transaction<'_>,
        snapshot: &mut store::Snapshot,
        update: Update,
    ) -> Result<(), ApiError> {
        let location = match update {
            Update::AddFilesystem { name, root, .. } => {
                store::check_projected_name(tx, &name, None).await?;
                self.admin
                    .register_local(&self.caller, &root, &name)
                    .await
                    .map_err(admin_error)?
            }
            Update::AddS3 {
                name,
                endpoint,
                bucket,
                region,
                access_key_id,
                secret_access_key,
                ..
            } => {
                store::check_projected_name(tx, &name, None).await?;
                let address = BucketAddress {
                    endpoint,
                    region,
                    bucket,
                };
                self.admin
                    .enroll_address(
                        &self.caller,
                        &address,
                        &name,
                        credentials(access_key_id, secret_access_key)?,
                    )
                    .await
                    .map_err(admin_error)?
            }
            Update::Rename { id, name, .. } => {
                let current = self.find(id).ok_or_else(conflict)?;
                store::check_projected_name(tx, &name, Some(id)).await?;
                self.admin
                    .rename_location(&self.caller, current.id, current.revision, &name)
                    .await
                    .map_err(admin_error)?
            }
            Update::Rotate {
                id,
                access_key_id,
                secret_access_key,
                ..
            } => {
                let current = self.find(id).ok_or_else(conflict)?;
                self.admin
                    .rotate_bucket(
                        &self.caller,
                        current.id,
                        current.revision,
                        credentials(access_key_id, secret_access_key)?,
                    )
                    .await
                    .map_err(admin_error)?
            }
            Update::MakeDefault { id, .. } => {
                store::reserve(tx, id).await?;
                super::confirm_managed(self.state, id).await?;
                snapshot.default_id = Some(id);
                return Ok(());
            }
            Update::Remove { id, .. } => return self.remove(tx, id).await,
        };
        store::project_destinations(tx, &[location]).await?;
        Ok(())
    }

    fn find(&self, id: Uuid) -> Option<&Location> {
        self.enrolled
            .iter()
            .find(|location| Uuid::from(location.id) == id)
    }

    async fn remove(self, tx: &mut Transaction<'_>, id: Uuid) -> Result<(), ApiError> {
        // Check Projects links and order against active writers before asking
        // Storage to forget an empty destination. A marker is never erased.
        if is_initial(self.state, id) {
            return Err(conflict());
        }
        store::remove(tx, id).await?;
        if let Some(current) = self
            .enrolled
            .into_iter()
            .find(|location| location.id == id.into())
        {
            self.admin
                .remove_empty(&self.caller, current)
                .await
                .map_err(admin_error)?;
        }
        Ok(())
    }
}

fn credentials(access: String, secret: String) -> Result<BucketCredentials, ApiError> {
    BucketCredentials::new(access, secret).map_err(|error| admin_error(error.into()))
}

fn registry_error(error: RegistryError) -> ApiError {
    admin_error(error.into())
}

fn admin_error(error: AdminError) -> ApiError {
    match error {
        AdminError::Forbidden | AdminError::Storage(StorageError::Forbidden) => ApiError(
            StatusCode::FORBIDDEN,
            "Only Admins can manage workshop settings.",
        ),
        AdminError::InvalidName => ApiError::invalid("Enter a location name of 1–80 characters."),
        AdminError::Conflict
        | AdminError::Missing
        | AdminError::Storage(StorageError::Conflict) => conflict(),
        other => ApiError::storage_cause("manage Storage destination")(other),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Profile;

    #[tokio::test]
    async fn a_projects_settings_grant_is_admin_only_for_its_own_storage_audience() {
        let (issuer, audience) = bind_caller_audience();
        let profile = Uuid::new_v4();
        let caller = issuer.issue(StorageSettingsAdmin(Profile(profile)));
        let identity = ProxyIdentity(audience);
        assert_eq!(
            identity.authorize(&caller, Action::Administer).await,
            Ok(Admission::Profile(profile.into()))
        );
        // This evidence says an Admin entered the Projects Settings route.
        // It is not authentication for opening another module or submitting work.
        for action in [Action::Submit, Action::ViewWorkshop] {
            assert_eq!(
                identity.authorize(&caller, action).await,
                Err(IdentityError::Forbidden)
            );
        }
        let (_, other) = bind_caller_audience();
        assert!(
            ProxyIdentity(other)
                .authorize(&caller, Action::Administer)
                .await
                .is_err()
        );
    }
}
