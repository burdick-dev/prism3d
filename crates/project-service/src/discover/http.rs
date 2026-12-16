use std::sync::Arc;

use axum::Json;
use axum::Router;
use axum::extract::DefaultBodyLimit;
use axum::extract::Request;
use axum::extract::State;
use axum::http::StatusCode;
use axum::http::header;
use axum::middleware;
use axum::middleware::Next;
use axum::response::Response;
use axum::routing::get;
use axum::routing::post;
use serde::Deserialize;
use serde::Serialize;
use sqlx::PgPool;

use super::communities;
use super::communities::Entry;
use super::credentials::Vault;
use super::credentials::valid_key;
use super::provider;
use super::provider::Provider;
use super::store;
use crate::Config;
use crate::Profile;

type Api<T> = Result<T, StatusCode>;

#[derive(Clone)]
struct Discover {
    pool: PgPool,
    builtin: Arc<Vec<Entry>>,
    vault: Option<Arc<Vault>>,
    web: provider::WebSearch,
}

pub(crate) fn routes(pool: PgPool, config: Config) -> Result<Router, String> {
    let web = provider::WebSearch::new().map_err(|_| "could not create web search client")?;
    Ok(router(Discover {
        pool,
        builtin: Arc::new(config.builtin),
        vault: config.vault.map(Arc::new),
        web,
    }))
}

fn router(state: Discover) -> Router {
    Router::new()
        .route("/api/projects/discover/settings", get(settings).put(save))
        .route("/api/projects/discover/test", post(test_connection))
        .route("/api/projects/discover/search", post(search))
        .layer(DefaultBodyLimit::max(16 * 1024))
        .layer(middleware::from_fn(no_store))
        .with_state(state)
}

async fn no_store(request: Request, next: Next) -> Response {
    let mut response = next.run(request).await;
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, "no-store".parse().unwrap());
    response
}

#[derive(Serialize)]
struct Settings {
    provider: Option<Provider>,
    has_api_key: bool,
    credentials_available: bool,
    communities: Vec<communities::Community>,
    providers: [provider::Choice; 2],
}

async fn settings(State(state): State<Discover>, profile: Profile) -> Api<Json<Settings>> {
    let current = store::read(&state.pool, profile.0)
        .await
        .map_err(database_failed)?;
    Ok(Json(Settings {
        provider: current.provider.as_deref().and_then(Provider::from_id),
        has_api_key: current.credential.is_some(),
        credentials_available: state.vault.is_some(),
        communities: communities::list(&state.builtin, current.communities.0),
        providers: provider::choices(),
    }))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Save {
    provider: Option<Provider>,
    api_key: Option<String>,
    custom_communities: Vec<Entry>,
}

async fn save(
    State(state): State<Discover>,
    profile: Profile,
    Json(body): Json<Save>,
) -> Api<StatusCode> {
    let communities = communities::normalize(body.custom_communities, &state.builtin)
        .ok_or(StatusCode::UNPROCESSABLE_ENTITY)?;
    let provider = body.provider.map(Provider::id);
    let encrypted = match body.api_key {
        Some(key) if valid_key(&key) => {
            let provider = provider.ok_or(StatusCode::UNPROCESSABLE_ENTITY)?;
            let vault = state
                .vault
                .as_deref()
                .ok_or(StatusCode::SERVICE_UNAVAILABLE)?;
            Some(
                vault
                    .seal(profile.0, provider, &key)
                    .ok_or_else(|| credential_failed("encrypt"))?,
            )
        }
        Some(_) => return Err(StatusCode::UNPROCESSABLE_ENTITY),
        None => None,
    };
    if !store::save(&state.pool, profile.0, provider, encrypted, communities)
        .await
        .map_err(database_failed)?
    {
        return Err(StatusCode::UNPROCESSABLE_ENTITY);
    }
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TestConnection {
    provider: Provider,
    api_key: Option<String>,
}

async fn test_connection(
    State(state): State<Discover>,
    profile: Profile,
    Json(body): Json<TestConnection>,
) -> Api<StatusCode> {
    let vault = state
        .vault
        .as_deref()
        .ok_or(StatusCode::SERVICE_UNAVAILABLE)?;
    let key = match body.api_key {
        Some(key) if valid_key(&key) => key,
        Some(_) => return Err(StatusCode::UNPROCESSABLE_ENTITY),
        None => {
            let saved = store::read(&state.pool, profile.0)
                .await
                .map_err(database_failed)?;
            if saved.provider.as_deref() != Some(body.provider.id()) {
                return Err(StatusCode::CONFLICT);
            }
            open_key(vault, profile, body.provider, saved.credential)?
        }
    };
    state
        .web
        .search(body.provider, &key, "example", &["example.com".into()])
        .await
        .map_err(provider_failed)?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Search {
    query: String,
    domains: Vec<String>,
}

#[derive(Serialize)]
struct SearchResults {
    results: Vec<provider::ResultItem>,
}

async fn search(
    State(state): State<Discover>,
    profile: Profile,
    Json(body): Json<Search>,
) -> Api<Json<SearchResults>> {
    let query = body.query.trim();
    if query.is_empty() || query.chars().count() > 200 || query.chars().any(char::is_control) {
        return Err(StatusCode::UNPROCESSABLE_ENTITY);
    }
    let saved = store::read(&state.pool, profile.0)
        .await
        .map_err(database_failed)?;
    if !communities::valid_scope(&body.domains, &state.builtin, &saved.communities.0) {
        return Err(StatusCode::UNPROCESSABLE_ENTITY);
    }
    let provider = saved
        .provider
        .as_deref()
        .and_then(Provider::from_id)
        .ok_or(StatusCode::CONFLICT)?;
    let vault = state
        .vault
        .as_deref()
        .ok_or(StatusCode::SERVICE_UNAVAILABLE)?;
    let key = open_key(vault, profile, provider, saved.credential)?;
    let results = state
        .web
        .search(provider, &key, query, &body.domains)
        .await
        .map_err(provider_failed)?;
    Ok(Json(SearchResults { results }))
}

fn open_key(
    vault: &Vault,
    profile: Profile,
    provider: Provider,
    credential: Option<Vec<u8>>,
) -> Api<String> {
    let bytes = credential.ok_or(StatusCode::CONFLICT)?;
    vault
        .open(profile.0, provider.id(), &bytes)
        .ok_or_else(|| credential_failed("decrypt"))
}

fn database_failed(error: sqlx::Error) -> StatusCode {
    tracing::error!(%error, "Discover settings database error");
    StatusCode::INTERNAL_SERVER_ERROR
}

fn credential_failed(operation: &'static str) -> StatusCode {
    tracing::error!(operation, "Discover credential error");
    StatusCode::INTERNAL_SERVER_ERROR
}

fn provider_failed(failure: provider::Failure) -> StatusCode {
    match failure {
        provider::Failure::ScopeTooLong | provider::Failure::KeyRejected => {
            StatusCode::UNPROCESSABLE_ENTITY
        }
        provider::Failure::Limit => StatusCode::TOO_MANY_REQUESTS,
        provider::Failure::Unavailable => StatusCode::BAD_GATEWAY,
    }
}

#[cfg(test)]
mod tests;
