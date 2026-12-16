use std::sync::Arc;

use axum::Json;
use axum::Router;
use axum::extract::DefaultBodyLimit;
use axum::extract::Request;
use axum::extract::State;
use axum::http::HeaderValue;
use axum::http::StatusCode;
use axum::http::header;
use axum::middleware;
use axum::middleware::Next;
use axum::response::IntoResponse;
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

mod settings;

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
        .route(
            "/api/projects/discover/settings",
            get(settings::read).put(settings::update),
        )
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
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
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
) -> Result<Json<SearchResults>, SearchError> {
    let query = body.query.trim();
    if query.is_empty() || query.chars().count() > 200 || query.chars().any(char::is_control) {
        return Err(StatusCode::UNPROCESSABLE_ENTITY.into());
    }
    let saved = store::read(&state.pool, profile.0)
        .await
        .map_err(database_failed)?;
    if !communities::valid_scope(&body.domains, &state.builtin, &saved.communities.0) {
        return Err(StatusCode::UNPROCESSABLE_ENTITY.into());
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
        .await?;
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
        .ok_or(StatusCode::CONFLICT)
}

fn database_failed(error: sqlx::Error) -> StatusCode {
    tracing::error!(%error, "Discover settings database error");
    StatusCode::INTERNAL_SERVER_ERROR
}

enum SearchError {
    Status(StatusCode),
    ScopeTooLong,
}

impl From<StatusCode> for SearchError {
    fn from(status: StatusCode) -> Self {
        Self::Status(status)
    }
}

impl From<provider::Failure> for SearchError {
    fn from(failure: provider::Failure) -> Self {
        match failure {
            provider::Failure::ScopeTooLong => Self::ScopeTooLong,
            other => Self::Status(provider_failed(other)),
        }
    }
}

impl IntoResponse for SearchError {
    fn into_response(self) -> Response {
        #[derive(Serialize)]
        struct Explanation {
            code: &'static str,
        }
        match self {
            Self::Status(status) => status.into_response(),
            Self::ScopeTooLong => (
                StatusCode::UNPROCESSABLE_ENTITY,
                Json(Explanation {
                    code: "scope_too_long",
                }),
            )
                .into_response(),
        }
    }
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
