use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::{Deserialize, Serialize};

use super::{Api, Discover, Failure, Page, Profile, Provider, SearchError, database_failed, store};

#[derive(Serialize)]
pub(super) struct Settings {
    available: Option<Vec<String>>,
    selected: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Edit {
    engines: Vec<String>,
}

fn require_installed(state: &Discover) -> Api<()> {
    state
        .require_enabled(Provider::Searxng)
        .map_err(|_disabled| StatusCode::NOT_FOUND)
}

pub(super) async fn read(State(state): State<Discover>, profile: Profile) -> Api<Json<Settings>> {
    require_installed(&state)?;
    let (saved, catalog) = tokio::join!(
        store::searxng_selection(&state.pool, profile.0),
        state.web.searxng_catalog(),
    );
    Ok(Json(Settings {
        available: catalog.map(|catalog| catalog.names()),
        selected: saved
            .map_err(database_failed)?
            .map_or_else(Vec::new, |saved| saved.engines),
    }))
}

pub(super) async fn update(
    State(state): State<Discover>,
    profile: Profile,
    Json(Edit { mut engines }): Json<Edit>,
) -> Result<StatusCode, SearchError> {
    require_installed(&state)?;
    if !engines.is_empty() {
        let catalog = state
            .web
            .searxng_catalog()
            .await
            .ok_or(SearchError::EnginesRequired)?;
        catalog
            .select(&engines)
            .ok_or(StatusCode::UNPROCESSABLE_ENTITY)?;
        engines.sort_unstable();
    }
    store::save_searxng_selection(&state.pool, profile.0, &engines)
        .await
        .map_err(database_failed)?;
    Ok(StatusCode::NO_CONTENT)
}

pub(super) async fn test(state: &Discover, profile: Profile) -> Result<Response, SearchError> {
    #[derive(Serialize)]
    struct TestResult {
        partial: bool,
        failed_engines: Vec<String>,
    }

    let page = search(state, profile, "example", &["example.com".into()], 1, None).await?;
    Ok(Json(TestResult {
        partial: page.results.partial,
        failed_engines: page.results.failed_engines,
    })
    .into_response())
}

pub(super) async fn search(
    state: &Discover,
    profile: Profile,
    query: &str,
    domains: &[String],
    page: u8,
    client_revision: Option<&str>,
) -> Result<Page, SearchError> {
    state.require_enabled(Provider::Searxng)?;
    let saved = store::searxng_selection(&state.pool, profile.0)
        .await
        .map_err(database_failed)?;
    let revision = saved.as_ref().map(|saved| saved.revision.to_string());
    if page > 1 && (revision.is_none() || client_revision != revision.as_deref()) {
        return Err(SearchError::EnginesChanged);
    }

    let saved = saved
        .filter(|saved| !saved.engines.is_empty())
        .ok_or(SearchError::EnginesRequired)?;
    let catalog = state
        .web
        .searxng_catalog()
        .await
        .ok_or(Failure::Unavailable)?;
    let engines = catalog
        .select(&saved.engines)
        .ok_or(SearchError::EnginesMissing)?;
    let results = state
        .web
        .search_searxng(engines, query, domains, page)
        .await?;
    Ok(Page {
        results,
        searxng_revision: revision,
        searxng_engines: Some(saved.engines),
    })
}
