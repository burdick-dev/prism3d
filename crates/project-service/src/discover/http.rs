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
use super::provider;
use super::provider::Failure;
use super::provider::Provider;
use super::store;
use super::valid_key;
use crate::Config;
use crate::Profile;
use crate::vault::Vault;

mod searxng;
mod settings;

type Api<T> = Result<T, StatusCode>;

#[derive(Clone)]
struct Discover {
    pool: PgPool,
    builtin: Arc<Vec<Entry>>,
    providers: Arc<[Provider]>,
    vault: Option<Arc<Vault>>,
    web: provider::WebSearch,
}

pub(crate) fn routes(pool: PgPool, config: Config) -> Result<Router, String> {
    let web = provider::WebSearch::new().map_err(|_| "could not create web search client")?;
    Ok(router(Discover {
        pool,
        providers: settings::enabled(config.searxng, config.serper),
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
            "/api/projects/discover/searxng",
            get(searxng::read).put(searxng::update),
        )
        .route("/api/projects/discover/test", post(test_connection))
        .route("/api/projects/discover/search", post(search))
        .layer(DefaultBodyLimit::max(16 * 1024))
        .layer(middleware::from_fn(crate::no_store))
        .with_state(state)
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
) -> Result<Response, SearchError> {
    let provider = body.provider;
    if let Some(key) = body.api_key {
        state.validate_draft(provider, &key).await?;
    } else if provider == Provider::Searxng {
        return searxng::test(&state, profile).await;
    } else {
        let saved = state
            .saved_key(profile, provider, store::KeyUse::Test)
            .await?;
        let result = state.check(provider, &saved.plain).await;
        if !state.record_check(profile, provider, saved, &result).await {
            return Err(StatusCode::CONFLICT.into());
        }
        result.map_err(provider_failed)?;
    }
    Ok(StatusCode::NO_CONTENT.into_response())
}

struct SavedKey {
    plain: String,
    observation: store::Observation,
}

impl Discover {
    fn require_enabled(&self, provider: Provider) -> Api<()> {
        if !self.providers.contains(&provider) {
            return Err(StatusCode::UNPROCESSABLE_ENTITY);
        }
        Ok(())
    }

    async fn saved_key(
        &self,
        profile: Profile,
        provider: Provider,
        purpose: store::KeyUse,
    ) -> Api<SavedKey> {
        self.require_enabled(provider)?;
        let vault = self
            .vault
            .as_deref()
            .ok_or(StatusCode::SERVICE_UNAVAILABLE)?;
        let observation = store::read_for_check(&self.pool, profile.0, provider.id(), purpose)
            .await
            .map_err(database_failed)?
            .ok_or(StatusCode::CONFLICT)?;
        let plain = vault
            .open(profile.0, provider.id(), &observation.credential)
            .ok_or(StatusCode::CONFLICT)?;
        Ok(SavedKey { plain, observation })
    }

    async fn validate_draft(&self, provider: Provider, key: &str) -> Api<&Vault> {
        self.require_enabled(provider)?;
        if provider == Provider::Searxng || !valid_key(key) {
            return Err(StatusCode::UNPROCESSABLE_ENTITY);
        }
        let vault = self
            .vault
            .as_deref()
            .ok_or(StatusCode::SERVICE_UNAVAILABLE)?;
        self.check(provider, key).await.map_err(provider_failed)?;
        Ok(vault)
    }

    async fn check(
        &self,
        provider: Provider,
        key: &str,
    ) -> Result<provider::SearchResults, Failure> {
        self.web
            .search_hosted(provider, Some(key), "example", &["example.com".into()], 1)
            .await
    }

    /// A superseded check cannot certify the new connection. A database outage
    /// while writing optional health should not hide the upstream result.
    async fn record_check(
        &self,
        profile: Profile,
        provider: Provider,
        saved: SavedKey,
        result: &Result<provider::SearchResults, Failure>,
    ) -> bool {
        let reason = match result {
            Ok(page) if !page.contacted => return true,
            Ok(_) => None,
            Err(Failure::ScopeTooLong | Failure::InvalidPage | Failure::Limit) => return true,
            Err(Failure::KeyRejected) => Some(store::KEY_REFUSED),
            Err(Failure::Unavailable) => Some("The search provider could not be reached."),
            Err(Failure::UnexpectedReply) => {
                Some("The search provider did not return a usable response.")
            }
        };
        store::record_check(
            &self.pool,
            profile.0,
            provider.id(),
            &saved.observation,
            reason,
        )
        .await
        .unwrap_or_else(|error| {
            database_failed(error);
            true
        })
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Search {
    provider: Provider,
    query: String,
    domains: Vec<String>,
    page: Option<u8>,
    searxng_revision: Option<String>,
}

#[derive(Serialize)]
struct Page {
    #[serde(flatten)]
    results: provider::SearchResults,
    #[serde(skip_serializing_if = "Option::is_none")]
    searxng_revision: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    searxng_engines: Option<Vec<String>>,
}

async fn search(
    State(state): State<Discover>,
    profile: Profile,
    Json(body): Json<Search>,
) -> Result<Json<Page>, SearchError> {
    let query = body.query.trim();
    if query.is_empty() || query.chars().count() > 200 || query.chars().any(char::is_control) {
        return Err(StatusCode::UNPROCESSABLE_ENTITY.into());
    }
    let custom = store::communities(&state.pool, profile.0)
        .await
        .map_err(database_failed)?;
    if !communities::valid_scope(&body.domains, &state.builtin, &custom) {
        return Err(StatusCode::UNPROCESSABLE_ENTITY.into());
    }
    let page = body.page.unwrap_or(1);
    if body.provider == Provider::Searxng {
        return searxng::search(
            &state,
            profile,
            query,
            &body.domains,
            page,
            body.searxng_revision.as_deref(),
        )
        .await
        .map(Json);
    }
    let key = state
        .saved_key(profile, body.provider, store::KeyUse::Search)
        .await
        .map_err(|status| match status {
            StatusCode::CONFLICT => SearchError::ProviderSetupRequired(status),
            other => SearchError::Status(other),
        })?;
    let results = state
        .web
        .search_hosted(body.provider, Some(&key.plain), query, &body.domains, page)
        .await;
    state
        .record_check(profile, body.provider, key, &results)
        .await;
    Ok(Json(Page {
        results: results?,
        searxng_revision: None,
        searxng_engines: None,
    }))
}

fn database_failed(error: sqlx::Error) -> StatusCode {
    tracing::error!(%error, "Discover settings database error");
    StatusCode::INTERNAL_SERVER_ERROR
}

enum SearchError {
    Status(StatusCode),
    ScopeTooLong,
    ProviderSetupRequired(StatusCode),
    EnginesRequired,
    EnginesChanged,
    EnginesMissing,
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
            provider::Failure::KeyRejected => {
                Self::ProviderSetupRequired(StatusCode::UNPROCESSABLE_ENTITY)
            }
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
        let (status, code) = match self {
            Self::Status(status) => return status.into_response(),
            Self::ScopeTooLong => (StatusCode::UNPROCESSABLE_ENTITY, "scope_too_long"),
            Self::ProviderSetupRequired(status) => (status, "search_provider_setup_required"),
            Self::EnginesRequired => (StatusCode::CONFLICT, "searxng_engines_required"),
            Self::EnginesChanged => (StatusCode::CONFLICT, "searxng_engines_changed"),
            Self::EnginesMissing => (StatusCode::CONFLICT, "searxng_engines_missing"),
        };
        (status, Json(Explanation { code })).into_response()
    }
}

fn provider_failed(failure: provider::Failure) -> StatusCode {
    match failure {
        provider::Failure::InvalidPage
        | provider::Failure::ScopeTooLong
        | provider::Failure::KeyRejected => StatusCode::UNPROCESSABLE_ENTITY,
        provider::Failure::Limit => StatusCode::TOO_MANY_REQUESTS,
        provider::Failure::Unavailable | provider::Failure::UnexpectedReply => {
            StatusCode::BAD_GATEWAY
        }
    }
}

#[cfg(test)]
mod tests;
