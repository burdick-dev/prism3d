//! The filament catalog over HTTP, answered from the catalog bundled into the image (ADR 0018),
//! with how many spools you own of each color. Every answer that shows catalog data carries the
//! catalog's credit.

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
use filament::catalog::Owned;
use filament::catalog::Query;
use filament::catalog::Unreadable;
use sea_query::{Asterisk, Expr, ExprTrait, Func, PostgresQueryBuilder, Query as SqlQuery};
use sea_query_sqlx::SqlxBinder;
use serde_json::json;
use sqlx::{AssertSqlSafe, PgPool};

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
pub async fn owned(pool: &PgPool) -> Result<Owned, sqlx::Error> {
    let (sql, args) = SqlQuery::select()
        .expr(Expr::col("catalog_id").cast_as("text"))
        .expr(Func::count(Expr::col(Asterisk)))
        .from("spools")
        .and_where(Expr::col("archived_at").is_null())
        .and_where(Expr::col("on_order").not())
        .and_where(Expr::col("catalog_id").is_not_null())
        .group_by_columns(["catalog_id"])
        .build_sqlx(PostgresQueryBuilder);
    let rows: Vec<(String, i64)> = sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_all(pool)
        .await?;
    Ok(rows
        .into_iter()
        .map(|(color, count)| (color, usize::try_from(count).unwrap_or(0)))
        .collect())
}

async fn overview(State(state): State<AppState>) -> Result<Response, Failure> {
    Ok(Json(state.catalog.overview()?).into_response())
}

async fn search(
    State(state): State<AppState>,
    UrlQuery(query): UrlQuery<Query>,
) -> Result<Response, Failure> {
    let owned = owned(&state.pool).await?;
    Ok(Json(state.catalog.search(&query, &owned)?).into_response())
}

async fn filament(
    State(state): State<AppState>,
    UrlPath(id): UrlPath<String>,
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
    Ok(Json(json!({
        "attribution": state.catalog.attribution(),
        "filament": filament,
        "owned": mine,
    }))
    .into_response())
}

/// One color with its filament, for the color's page, and how many spools you own of it.
async fn color(
    State(state): State<AppState>,
    UrlPath(id): UrlPath<String>,
) -> Result<Response, Failure> {
    let Some((filament, color)) = state.catalog.color(&id)? else {
        return Ok(StatusCode::NOT_FOUND.into_response());
    };
    let owned = owned(&state.pool).await?;
    Ok(Json(json!({
        "attribution": state.catalog.attribution(),
        "filament": filament,
        "color": color,
        "owned": owned.get(&color.id).copied().unwrap_or(0),
    }))
    .into_response())
}
