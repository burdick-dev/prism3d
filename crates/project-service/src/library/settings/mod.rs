mod edit;
mod store;
mod vault;

use std::time::Duration;

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use futures_util::{StreamExt, stream};
use serde::Serialize;
use sqlx::PgTransaction;
use uuid::Uuid;

use super::storage::{Backend, Bucket, Destination, Storage};
use super::{ApiError, Library};
use crate::Profile;
use store::Location;

pub(super) use edit::put;
pub(crate) use store::register_deployment;
pub(super) use store::{default_id, lock, reserve, try_exclusive};
pub(crate) use vault::StorageKey;

pub(super) const PROBE_TIMEOUT: Duration = Duration::from_secs(8);

#[derive(Serialize)]
pub(super) struct Settings {
    revision: Uuid,
    can_add_s3: bool,
    roots: Vec<String>,
    locations: Vec<Summary>,
}

#[derive(Serialize)]
struct Summary {
    id: Uuid,
    name: String,
    kind: String,
    is_default: bool,
    available: bool,
    in_use: bool,
    external: Option<Destination>,
    root: Option<String>,
}

fn conflict() -> ApiError {
    ApiError(
        StatusCode::CONFLICT,
        "Storage changed or is in use. Reload the locations and try again.",
    )
}

impl Location {
    fn s3(&self, state: &Library) -> Option<Bucket> {
        if self.kind == "deployment" {
            return state
                .storage
                .deployment_bucket()
                .filter(|bucket| self.bound_destination.as_deref() == Some(bucket.id.as_slice()))
                .cloned();
        }
        let destination = self.external()?;
        let pair = state
            .storage_key
            .as_ref()?
            .open(&destination, self.credentials.as_ref()?)?;
        let bucket = Bucket::new(
            &destination,
            pair.access_key_id,
            pair.secret_access_key,
            "external",
        );
        (self.bound_destination.as_deref() == Some(bucket.id.as_slice())).then_some(bucket)
    }

    async fn backend(&self, state: &Library) -> Result<Backend, ApiError> {
        if let Some(root) = self.root.as_ref() {
            let path = state
                .storage_roots
                .get(root)
                .ok_or_else(|| ApiError::storage("resolve server root"))?;
            let identity = self
                .root_id
                .ok_or_else(|| ApiError::internal("read root binding"))?;
            return tokio::time::timeout(PROBE_TIMEOUT, Backend::filesystem(path, identity, false))
                .await
                .map_err(|_elapsed| ApiError::storage("time out opening storage root"))?;
        }
        self.s3(state)
            .map(Backend::S3)
            .ok_or_else(|| ApiError::storage("resolve project location"))
    }

    async fn available(&self, state: &Library) -> bool {
        let probe = async {
            match self.backend(state).await {
                Ok(backend) => backend.available().await,
                Err(_) => false,
            }
        };
        tokio::time::timeout(PROBE_TIMEOUT, probe)
            .await
            .unwrap_or(false)
    }

    fn display_kind(&self) -> &str {
        match self.kind.as_str() {
            "deployment"
                if self.bound_destination.as_deref()
                    == Some(Storage::bundled_destination().id("bundled").as_slice()) =>
            {
                "bundled"
            }
            "deployment" => "managed",
            kind => kind,
        }
    }

    async fn summary(self, state: &Library, default: Option<Uuid>) -> Summary {
        let available = self.available(state).await;
        let external = self.external();
        let kind = self.display_kind().to_owned();
        Summary {
            id: self.id,
            name: self.name,
            kind,
            is_default: default == Some(self.id),
            available,
            in_use: self.in_use,
            external,
            root: self.root,
        }
    }
}

/// Resolve an already-authorized read at its persisted location, never the default.
pub(super) async fn reader(state: &Library, id: Uuid) -> Result<Backend, ApiError> {
    store::location(&state.pool, id).await?.backend(state).await
}

pub(super) async fn backend(
    tx: &mut PgTransaction<'_>,
    state: &Library,
    id: Uuid,
) -> Result<Backend, ApiError> {
    store::location(&mut **tx, id).await?.backend(state).await
}

pub(super) async fn configured(state: &Library) -> Result<bool, ApiError> {
    // Browsing and search should not wait for a remote bucket probe.
    let any: bool = sqlx::query_scalar("select exists(select from project_storage_locations)")
        .fetch_one(&state.pool)
        .await?;
    Ok(any)
}

/// A picker is not a storage probe. Check only whether a location is
/// configured here; actual availability is checked during the authorized write.
pub(super) async fn destinations(
    State(state): State<Library>,
    _: Profile,
) -> Result<Json<serde_json::Value>, ApiError> {
    let registry = store::read(&state.pool).await?;
    let locations: Vec<_> = registry.locations.iter().map(|location| {
        let configured = match &location.root {
            Some(root) => state.storage_roots.contains_key(root) && location.root_id.is_some(),
            None if location.kind == "deployment" => state.storage.deployment_bucket().is_some_and(|bucket| {
                location.bound_destination.as_deref() == Some(bucket.id.as_slice())
            }),
            None => state.storage_key.is_some() && location.credentials.is_some(),
        };
        serde_json::json!({
            "id": location.id, "name":location.name, "kind":location.display_kind(),
            "is_default":registry.settings.default_id == Some(location.id), "available":configured,
        })
    }).collect();
    Ok(Json(serde_json::json!({"locations":locations})))
}

pub(super) async fn get(
    State(state): State<Library>,
    _: Profile,
) -> Result<Json<Settings>, ApiError> {
    let registry = store::read(&state.pool).await?;
    let roots = state
        .storage_roots
        .keys()
        .filter(|name| {
            !registry
                .locations
                .iter()
                .any(|location| location.root.as_ref() == Some(*name))
        })
        .cloned()
        .collect();
    // Probe independently and outside the snapshot transaction. Preserve order.
    let locations = stream::iter(registry.locations)
        .map(|location| location.summary(&state, registry.settings.default_id))
        .buffered(4)
        .collect()
        .await;
    Ok(Json(Settings {
        revision: registry.settings.revision,
        can_add_s3: state.storage_key.is_some(),
        roots,
        locations,
    }))
}
