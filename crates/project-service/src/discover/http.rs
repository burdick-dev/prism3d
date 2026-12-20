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
use super::credentials::valid_key;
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
) -> Api<StatusCode> {
    let provider = body.provider;
    if let Some(key) = body.api_key {
        state.validate_draft(provider, &key).await?;
    } else {
        let saved = state.saved_key(profile, provider).await?;
        let result = state
            .check(provider, saved.as_ref().map(|key| key.plain.as_str()))
            .await;
        if !state.record_check(profile, provider, saved, &result).await {
            return Err(StatusCode::CONFLICT);
        }
        result.map_err(provider_failed)?;
    }
    Ok(StatusCode::NO_CONTENT)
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

    async fn saved_key(&self, profile: Profile, provider: Provider) -> Api<Option<SavedKey>> {
        self.require_enabled(provider)?;
        if provider == Provider::Searxng {
            return Ok(None);
        }
        let vault = self
            .vault
            .as_deref()
            .ok_or(StatusCode::SERVICE_UNAVAILABLE)?;
        let observation = store::read_for_check(&self.pool, profile.0, provider.id())
            .await
            .map_err(database_failed)?
            .ok_or(StatusCode::CONFLICT)?;
        let plain = vault
            .open(profile.0, provider.id(), &observation.credential)
            .ok_or(StatusCode::CONFLICT)?;
        Ok(Some(SavedKey { plain, observation }))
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
        self.check(provider, Some(key))
            .await
            .map_err(provider_failed)?;
        Ok(vault)
    }

    async fn check(
        &self,
        provider: Provider,
        key: Option<&str>,
    ) -> Result<provider::SearchResults, Failure> {
        self.web
            .search(provider, key, "example", &["example.com".into()], 1)
            .await
    }

    /// A superseded check cannot certify the new connection. A database outage
    /// while writing optional health should not hide the upstream result.
    async fn record_check(
        &self,
        profile: Profile,
        provider: Provider,
        saved: Option<SavedKey>,
        result: &Result<provider::SearchResults, Failure>,
    ) -> bool {
        let Some(saved) = saved else { return true };
        let reason = match result {
            Ok(page) if !page.contacted => return true,
            Ok(_) => None,
            Err(Failure::ScopeTooLong | Failure::InvalidPage | Failure::Limit) => return true,
            Err(Failure::KeyRejected) => Some("The provider rejected the saved API key."),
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
}

async fn search(
    State(state): State<Discover>,
    profile: Profile,
    Json(body): Json<Search>,
) -> Result<Json<provider::SearchResults>, SearchError> {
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
    let key = state.saved_key(profile, body.provider).await?;
    let results = state
        .web
        .search(
            body.provider,
            key.as_ref().map(|key| key.plain.as_str()),
            query,
            &body.domains,
            body.page.unwrap_or(1),
        )
        .await;
    state
        .record_check(profile, body.provider, key, &results)
        .await;
    Ok(Json(results?))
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
