use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use serde::Deserialize;
use serde::Serialize;

use crate::discover::credentials::valid_key;

use super::Api;
use super::Discover;
use super::Profile;
use super::communities;
use super::database_failed;
use super::open_key;
use super::provider;
use super::provider::Provider;
use super::provider_failed;
use super::record_check;
use super::store;
use communities::Entry;

#[derive(Serialize)]
pub(super) struct Settings {
    provider: Option<Provider>,
    provider_revision: String,
    has_api_key: bool,
    credentials_available: bool,
    key_needs_replacement: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    status: Option<ConnectionStatus>,
    communities: Vec<communities::Community>,
    providers: [provider::Choice; 2],
}

#[derive(Serialize)]
struct ConnectionStatus {
    state: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    checked_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    reason: Option<String>,
}

impl ConnectionStatus {
    fn unchecked(reason: &str) -> Self {
        Self {
            state: "not_connected",
            checked_at: None,
            reason: Some(reason.into()),
        }
    }

    fn from_saved(
        saved: &store::Saved,
        vault_available: bool,
        key_needs_replacement: bool,
    ) -> Self {
        if !vault_available {
            return Self::unchecked("Search credentials are unavailable on this server.");
        }
        if key_needs_replacement {
            return Self::unchecked("Replace the saved API key to reconnect.");
        }
        let Some(checked_at) = saved.checked_at.clone() else {
            return Self::unchecked("The saved connection has not been checked.");
        };
        Self {
            state: if saved.connection_error.is_none() {
                "connected"
            } else {
                "not_connected"
            },
            checked_at: Some(checked_at),
            reason: saved.connection_error.clone(),
        }
    }
}

pub(super) async fn read(State(state): State<Discover>, profile: Profile) -> Api<Json<Settings>> {
    let saved = store::read(&state.pool, profile.0)
        .await
        .map_err(database_failed)?;
    let provider = saved.provider.as_deref().and_then(Provider::from_id);
    let key_needs_replacement = match (&state.vault, provider, &saved.credential) {
        (Some(vault), Some(provider), Some(bytes)) => {
            vault.open(profile.0, provider.id(), bytes).is_none()
        }
        _ => false,
    };
    Ok(Json(Settings {
        provider,
        provider_revision: saved.provider_revision.to_string(),
        has_api_key: saved.credential.is_some(),
        credentials_available: state.vault.is_some(),
        key_needs_replacement,
        status: provider.map(|_| {
            ConnectionStatus::from_saved(&saved, state.vault.is_some(), key_needs_replacement)
        }),
        communities: communities::list(&state.builtin, saved.communities.0),
        providers: provider::choices(),
    }))
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Edit {
    SaveProvider { provider: Provider, api_key: String },
    RemoveProvider { provider_revision: String },
    AddCommunity { community: Entry },
    RemoveCommunity { domain: String },
}

pub(super) async fn update(
    State(state): State<Discover>,
    profile: Profile,
    Json(edit): Json<Edit>,
) -> Api<StatusCode> {
    match edit {
        Edit::SaveProvider { provider, api_key } => {
            save_provider(&state, profile, provider, &api_key).await?
        }
        Edit::RemoveProvider { provider_revision } => {
            remove_provider(&state, profile, &provider_revision).await?
        }
        Edit::AddCommunity { community } => add_community(&state, profile, community).await?,
        Edit::RemoveCommunity { domain } => remove_community(&state, profile, &domain).await?,
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn save_provider(
    state: &Discover,
    profile: Profile,
    provider: Provider,
    key: &str,
) -> Api<()> {
    if !valid_key(key) {
        return Err(StatusCode::UNPROCESSABLE_ENTITY);
    }
    let vault = state
        .vault
        .as_deref()
        .ok_or(StatusCode::SERVICE_UNAVAILABLE)?;
    let revision = store::provider_revision(&state.pool, profile.0)
        .await
        .map_err(database_failed)?;
    state
        .web
        .verify(provider, key)
        .await
        .map_err(provider_failed)?;
    let credential = vault.seal(profile.0, provider.id(), key).ok_or_else(|| {
        tracing::error!("Could not encrypt Discover credential");
        StatusCode::INTERNAL_SERVER_ERROR
    })?;
    let changed = store::save_provider(&state.pool, profile.0, provider.id(), credential, revision)
        .await
        .map_err(database_failed)?;
    if !changed {
        return Err(StatusCode::CONFLICT);
    }
    Ok(())
}

async fn remove_provider(state: &Discover, profile: Profile, revision: &str) -> Api<()> {
    let revision = revision
        .parse::<i64>()
        .map_err(|_| StatusCode::UNPROCESSABLE_ENTITY)?;
    let changed = store::remove_provider(&state.pool, profile.0, revision)
        .await
        .map_err(database_failed)?;
    if !changed {
        return Err(StatusCode::CONFLICT);
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct TestConnection {
    provider: Provider,
    api_key: Option<String>,
}

pub(super) async fn test_connection(
    State(state): State<Discover>,
    profile: Profile,
    Json(body): Json<TestConnection>,
) -> Api<StatusCode> {
    let vault = state
        .vault
        .as_deref()
        .ok_or(StatusCode::SERVICE_UNAVAILABLE)?;
    let provider = body.provider;
    if let Some(key) = body.api_key {
        if !valid_key(&key) {
            return Err(StatusCode::UNPROCESSABLE_ENTITY);
        }
        state
            .web
            .verify(provider, &key)
            .await
            .map_err(provider_failed)?;
    } else {
        let saved = store::read_for_check(&state.pool, profile.0)
            .await
            .map_err(database_failed)?;
        if saved.provider.as_deref() != Some(provider.id()) {
            return Err(StatusCode::CONFLICT);
        }
        let key = open_key(vault, profile, provider, saved.credential.as_deref())?;
        let result = state.web.verify(provider, &key).await;
        record_check(&state, profile, &saved, &result).await;
        result.map_err(provider_failed)?;
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn add_community(state: &Discover, profile: Profile, entry: Entry) -> Api<()> {
    let entry = entry.normalized().ok_or(StatusCode::UNPROCESSABLE_ENTITY)?;
    let changed = store::edit_communities(&state.pool, profile.0, |custom| {
        communities::add(custom, &state.builtin, entry)
    })
    .await
    .map_err(database_failed)?;
    if !changed {
        return Err(StatusCode::CONFLICT);
    }
    Ok(())
}

async fn remove_community(state: &Discover, profile: Profile, domain: &str) -> Api<()> {
    store::edit_communities(&state.pool, profile.0, |custom| {
        let count = custom.len();
        custom.retain(|entry| entry.domain != domain);
        custom.len() != count
    })
    .await
    .map_err(database_failed)?;
    Ok(())
}
