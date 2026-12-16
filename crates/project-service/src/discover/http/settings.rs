use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use serde::Deserialize;
use serde::Serialize;

use super::Api;
use super::Discover;
use super::Profile;
use super::communities;
use super::database_failed;
use super::provider;
use super::provider::Provider;
use super::store;
use super::valid_key;
use communities::Entry;

#[derive(Serialize)]
pub(super) struct Settings {
    provider: Option<Provider>,
    has_api_key: bool,
    credentials_available: bool,
    key_needs_replacement: bool,
    communities: Vec<communities::Community>,
    providers: [provider::Choice; 2],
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
        has_api_key: saved.credential.is_some(),
        credentials_available: state.vault.is_some(),
        key_needs_replacement,
        communities: communities::list(&state.builtin, saved.communities.0),
        providers: provider::choices(),
    }))
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Edit {
    SaveProvider { provider: Provider, api_key: String },
    RemoveProvider {},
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
        Edit::RemoveProvider {} => store::remove_provider(&state.pool, profile.0)
            .await
            .map_err(database_failed)?,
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
    let credential = vault.seal(profile.0, provider.id(), key).ok_or_else(|| {
        tracing::error!("Could not encrypt Discover credential");
        StatusCode::INTERNAL_SERVER_ERROR
    })?;
    store::save_provider(&state.pool, profile.0, provider.id(), credential)
        .await
        .map_err(database_failed)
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
