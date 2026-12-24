//! The filament catalog over HTTP, answered from the catalog bundled into the image (ADR 0018),
//! with how many spools you own of each color. Every answer that shows catalog data carries the
//! catalog's credit.

use crate::database::{Pool, query_pool};
use std::collections::BTreeMap;
use std::path::Path;
use std::path::PathBuf;

use axum::Json;
use axum::Router;
use axum::extract::Path as UrlPath;
use axum::extract::Query as UrlQuery;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::response::Response;
use axum::routing::get;
use filament::catalog::Catalog;
use filament::catalog::CatalogLocale;
use filament::catalog::Color;
use filament::catalog::Filament;
use filament::catalog::Owned;
use filament::catalog::Query;
use filament::catalog::Unreadable;
use sea_query::{Asterisk, Expr, ExprTrait, Func, Query as SqlQuery};
use serde::{Deserialize, Serialize};

use crate::AppState;
use crate::Failure;

/// Reads the catalog in `folder` into memory. Without `catalog.sqlite` the catalog is empty and
/// the service still starts, as it does in development. A catalog that cannot be read, or whose
/// schema is not the one this service reads, must stop startup.
pub fn load(folder: &Path) -> Result<Catalog, String> {
    match Catalog::open(folder) {
        Ok(Some(catalog)) => {
            tracing::info!(version = catalog.version(), "filament catalog loaded");
            Ok(catalog)
        }
        Ok(None) => {
            tracing::warn!(folder = %folder.display(), "no filament catalog; it is empty");
            Ok(Catalog::empty())
        }
        Err(error) => Err(format!("filament catalog unreadable: {error}")),
    }
}

/// Why the image build refuses a catalog.
#[derive(Debug, thiserror::Error)]
pub enum CatalogRefused {
    #[error("no filament catalog in {}", .0.display())]
    Missing(PathBuf),
    #[error("filament catalog unreadable: {0}")]
    Unreadable(#[source] Unreadable),
    /// It opens, but a page of it could not be answered.
    #[error("filament catalog unreadable: {0}")]
    Unanswered(#[source] filament::catalog::Error),
}

/// Opens the catalog in `folder` as startup does, and refuses a missing one, or one with an
/// erratum the filament page could not read, which startup would skip. The image build runs
/// it, so an image never carries a catalog the service would refuse. Answers what it holds.
pub fn check(folder: &Path) -> Result<String, CatalogRefused> {
    let catalog = Catalog::open(folder)
        .map_err(CatalogRefused::Unreadable)?
        .ok_or_else(|| CatalogRefused::Missing(folder.to_path_buf()))?;
    // A running service skips an erratum it could not read; an image never carries one.
    catalog.check_errata().map_err(CatalogRefused::Unreadable)?;
    let overview = catalog.overview().map_err(CatalogRefused::Unanswered)?;
    Ok(format!(
        "filament catalog {}: {} filaments from {} brands",
        overview.version.unwrap_or("without a version"),
        overview.filament_count,
        overview.brand_count
    ))
}

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/filament/catalog", get(overview))
        .route("/api/filament/catalog/filaments", get(search))
        .route("/api/filament/catalog/filaments/{id}", get(filament))
        .route("/api/filament/catalog/colors/{id}", get(color))
}

/// Spools that are not archived or on order, by the catalog color they are.
pub async fn owned(pool: &Pool) -> Result<Owned, sqlx::Error> {
    let rows: Vec<(uuid::Uuid, i64)> = query_pool!(
        pool,
        SqlQuery::select()
            .column("catalog_id")
            .expr(Func::count(Expr::col(Asterisk)))
            .from("spools")
            .and_where(Expr::col("archived_at").is_null())
            .and_where(Expr::col("on_order").not())
            .and_where(Expr::col("catalog_id").is_not_null())
            .group_by_columns(["catalog_id"]),
        query_as_with,
        fetch_all
    )?;
    Ok(rows
        .into_iter()
        .map(|(color, count)| (color.to_string(), usize::try_from(count).unwrap_or(0)))
        .collect())
}

async fn overview(State(state): State<AppState>) -> Result<Response, Failure> {
    Ok(Json(state.catalog.overview()?).into_response())
}

async fn search(
    State(state): State<AppState>,
    UrlQuery(query): UrlQuery<Query>,
    UrlQuery(language): UrlQuery<LanguageQuery>,
) -> Result<Response, Failure> {
    let owned = owned(&state.pool).await?;
    let locale = CatalogLocale::parse(language.locale.as_deref());
    Ok(Json(
        state
            .catalog
            .search_for_locale(&query, &owned, locale.as_ref())?,
    )
    .into_response())
}

#[derive(Deserialize)]
struct LanguageQuery {
    locale: Option<String>,
}

#[derive(Serialize)]
struct FilamentPage<'a> {
    attribution: Option<&'a str>,
    filament: Filament,
    owned: Owned,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    localized_names: BTreeMap<String, String>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    approximate_swatches: BTreeMap<String, String>,
}

async fn filament(
    State(state): State<AppState>,
    UrlPath(id): UrlPath<String>,
    UrlQuery(language): UrlQuery<LanguageQuery>,
) -> Result<Response, Failure> {
    let Some(filament) = state.catalog.filament(&id)? else {
        return Ok(StatusCode::NOT_FOUND.into_response());
    };
    let owned = owned(&state.pool).await?;
    // How many you own of each of its colors, for "You own N" on its colors.
    let mine: Owned = filament
        .colors
        .iter()
        .filter_map(|color| owned.get_key_value(&color.id))
        .map(|(color, count)| (color.clone(), *count))
        .collect();
    let localized_names = match CatalogLocale::parse(language.locale.as_deref()) {
        Some(locale) => state.catalog.localized_names(&filament.id, &locale)?,
        None => BTreeMap::new(),
    };
    let approximate_swatches = state.catalog.approximate_swatches(&filament.id)?;
    Ok(Json(FilamentPage {
        attribution: state.catalog.attribution(),
        filament,
        owned: mine,
        localized_names,
        approximate_swatches,
    })
    .into_response())
}

#[derive(Serialize)]
struct ColorPage<'a> {
    attribution: Option<&'a str>,
    filament: Filament,
    color: Color,
    owned: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    localized_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    approximate_swatch: Option<String>,
}

/// One color with its filament, for the color's page, and how many spools you own of it.
async fn color(
    State(state): State<AppState>,
    UrlPath(id): UrlPath<String>,
    UrlQuery(language): UrlQuery<LanguageQuery>,
) -> Result<Response, Failure> {
    let Some((filament, color)) = state.catalog.color(&id)? else {
        return Ok(StatusCode::NOT_FOUND.into_response());
    };
    let owned = owned(&state.pool).await?;
    let localized_name = match CatalogLocale::parse(language.locale.as_deref()) {
        Some(locale) => state.catalog.localized_name(&color.id, &locale)?,
        None => None,
    };
    let approximate_swatch = state
        .catalog
        .approximate_swatches(&filament.id)?
        .remove(&color.id);
    Ok(Json(ColorPage {
        attribution: state.catalog.attribution(),
        filament,
        owned: owned.get(&color.id).copied().unwrap_or(0),
        color,
        localized_name,
        approximate_swatch,
    })
    .into_response())
}
