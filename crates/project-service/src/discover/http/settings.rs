use std::sync::Arc;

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
use super::provider::Provider;
use super::store;
use communities::Entry;

#[derive(Serialize)]
pub(super) struct Settings {
    credentials_available: bool,
    communities: Vec<communities::Community>,
    providers: Vec<Choice>,
}

#[derive(Serialize)]
struct Choice {
    id: Provider,
    name: &'static str,
    key_url: Option<&'static str>,
    terms_url: Option<&'static str>,
    has_api_key: bool,
    key_needs_replacement: bool,
    connection_revision: String,
    checked_at: Option<i64>,
    connection_error: Option<String>,
}

/// This order also determines the default from the usable connections.
pub(super) fn enabled(searxng: bool, serper: bool) -> Arc<[Provider]> {
    searxng
        .then_some(Provider::Searxng)
        .into_iter()
        .chain([Provider::Brave, Provider::Tavily])
        .chain(serper.then_some(Provider::Serper))
        .collect()
}

fn choice(
    provider: Provider,
    state: &Discover,
    profile: Profile,
    connections: &[store::Connection],
) -> Choice {
    let (name, key_url, terms_url) = match provider {
        Provider::Searxng => ("SearXNG", None, None),
        Provider::Brave => (
            "Brave Search",
            Some("https://api-dashboard.search.brave.com/documentation/quickstart"),
            Some("https://api-dashboard.search.brave.com/documentation/resources/terms-of-service"),
        ),
        Provider::Tavily => (
            "Tavily",
            Some("https://app.tavily.com/"),
            Some("https://www.tavily.com/terms"),
        ),
        Provider::Serper => (
            "Serper",
            Some("https://serper.dev/api-keys"),
            Some("https://serper.dev/terms"),
        ),
    };
    let saved = connections.iter().find(|row| row.provider == provider.id());
    let credential = saved.and_then(|row| row.credential.as_deref());
    let key_needs_replacement = credential
        .zip(state.vault.as_deref())
        .is_some_and(|(bytes, vault)| vault.open(profile.0, provider.id(), bytes).is_none());
    let health = saved.filter(|_| state.vault.is_some() && !key_needs_replacement);
    Choice {
        id: provider,
        name,
        key_url,
        terms_url,
        has_api_key: credential.is_some(),
        key_needs_replacement,
        connection_revision: saved.map_or(0, |row| row.provider_revision).to_string(),
        checked_at: health.and_then(|row| row.checked_at),
        connection_error: health.and_then(|row| row.connection_error.clone()),
    }
}

pub(super) async fn read(State(state): State<Discover>, profile: Profile) -> Api<Json<Settings>> {
    let (custom, connections) = tokio::try_join!(
        store::communities(&state.pool, profile.0),
        store::connections(&state.pool, profile.0),
    )
    .map_err(database_failed)?;
    Ok(Json(Settings {
        credentials_available: state.vault.is_some(),
        communities: communities::list(&state.builtin, custom),
        providers: state
            .providers
            .iter()
            .map(|id| choice(*id, &state, profile, &connections))
            .collect(),
    }))
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Edit {
    SaveProvider {
        provider: Provider,
        api_key: String,
    },
    RemoveProvider {
        provider: Provider,
        connection_revision: String,
    },
    AddCommunity {
        community: Entry,
    },
    RemoveCommunity {
        domain: String,
    },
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
        Edit::RemoveProvider {
            provider,
            connection_revision,
        } => remove_provider(&state, profile, provider, &connection_revision).await?,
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
    // Snapshot the revision before sending the verification request, not after it.
    let revision = store::provider_revision(&state.pool, profile.0, provider.id())
        .await
        .map_err(database_failed)?;
    let vault = state.validate_draft(provider, key).await?;
    let credential = vault.seal(profile.0, provider.id(), key).ok_or_else(|| {
        tracing::error!("Could not encrypt Discover credential");
        StatusCode::INTERNAL_SERVER_ERROR
    })?;
    replace_provider(state, profile, provider, revision, Some(credential)).await
}

async fn remove_provider(
    state: &Discover,
    profile: Profile,
    provider: Provider,
    revision: &str,
) -> Api<()> {
    state.require_enabled(provider)?;
    if provider == Provider::Searxng {
        return Err(StatusCode::UNPROCESSABLE_ENTITY);
    }
    let revision = revision
        .parse::<i64>()
        .map_err(|_| StatusCode::UNPROCESSABLE_ENTITY)?;
    replace_provider(state, profile, provider, revision, None).await
}

async fn replace_provider(
    state: &Discover,
    profile: Profile,
    provider: Provider,
    revision: i64,
    credential: Option<Vec<u8>>,
) -> Api<()> {
    let changed =
        store::replace_provider(&state.pool, profile.0, provider.id(), revision, credential)
            .await
            .map_err(database_failed)?;
    changed.then_some(()).ok_or(StatusCode::CONFLICT)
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
