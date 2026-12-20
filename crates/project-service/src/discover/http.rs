use std::sync::Arc;

use axum::Json;
use axum::Router;
use axum::extract::DefaultBodyLimit;
use axum::extract::State;
use axum::http::StatusCode;
use axum::middleware;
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
use super::provider;
use super::provider::Failure;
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
        .route(
            "/api/projects/discover/test",
            post(settings::test_connection),
        )
        .route("/api/projects/discover/search", post(search))
        .layer(DefaultBodyLimit::max(16 * 1024))
        .layer(middleware::from_fn(crate::no_store))
        .with_state(state)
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
    let saved = store::read_for_check(&state.pool, profile.0)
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
    let key = open_key(vault, profile, provider, saved.credential.as_deref())?;
    let results = state.web.search(provider, &key, query, &body.domains).await;
    record_check(&state, profile, &saved, &results).await;
    Ok(Json(SearchResults { results: results? }))
}

fn open_key(
    vault: &Vault,
    profile: Profile,
    provider: Provider,
    credential: Option<&[u8]>,
) -> Api<String> {
    let bytes = credential.ok_or(StatusCode::CONFLICT)?;
    vault
        .open(profile.0, provider.id(), bytes)
        .ok_or(StatusCode::CONFLICT)
}

async fn record_check<T>(
    state: &Discover,
    profile: Profile,
    saved: &store::Saved,
    result: &Result<T, Failure>,
) {
    let reason = match result {
        Ok(_) => None,
        // A query or quota limit says nothing about the saved connection's health.
        Err(Failure::ScopeTooLong | Failure::Limit) => return,
        Err(Failure::KeyRejected) => Some("The provider rejected the saved API key."),
        Err(Failure::Unavailable) => Some("The search provider could not be reached."),
        Err(Failure::UnexpectedReply) => {
            Some("The search provider did not return a usable response.")
        }
    };
    // Recording health must not change the outcome of a search or test.
    if let Err(error) = store::record_check(&state.pool, profile.0, saved, reason).await {
        database_failed(error);
    }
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

impl From<Failure> for SearchError {
    fn from(failure: Failure) -> Self {
        match failure {
            Failure::ScopeTooLong => Self::ScopeTooLong,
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

fn provider_failed(failure: Failure) -> StatusCode {
    match failure {
        Failure::ScopeTooLong | Failure::KeyRejected => StatusCode::UNPROCESSABLE_ENTITY,
        Failure::Limit => StatusCode::TOO_MANY_REQUESTS,
        Failure::Unavailable | Failure::UnexpectedReply => StatusCode::BAD_GATEWAY,
    }
}

#[cfg(test)]
mod tests;
