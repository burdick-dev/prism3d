//! The filament catalog over HTTP, answered from the catalogs baked into the image (ADR 0016),
//! with how many spools you own of each color. Every answer that shows catalog data carries the
//! catalogs' credit.

use std::io::ErrorKind;
use std::path::Path;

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
use filament::catalog::Inputs;
use filament::catalog::Owned;
use filament::catalog::Query;
use serde_json::json;
use sqlx::PgPool;

use crate::AppState;
use crate::Failure;

/// The Open Filament Database snapshot, as published (`all.json`).
pub const OFDB: &str = "ofdb.json";
/// The OpenPrintTag database, gathered into one file by the image build.
pub const OPENPRINTTAG: &str = "openprinttag.json";
/// FilamentColors.xyz swatches, gathered from its API by the image build.
pub const FILAMENTCOLORS: &str = "filamentcolors.json";
/// Makers' data sheets, as burdick-dev/prism3d-filament-catalog publishes them.
pub const DATASHEETS: &str = "datasheets.json";

/// Reads and merges the catalogs in `folder`. Without the Open Filament Database snapshot the
/// catalog is empty and the service still starts; without another catalog it is left out. A
/// catalog that cannot be read must stop startup.
pub fn load(folder: &Path) -> Result<Catalog, String> {
    let Some(ofdb) = read(folder, OFDB)? else {
        tracing::warn!(folder = %folder.display(), "no filament catalog snapshot; it is empty");
        return Ok(Catalog::default());
    };
    let openprinttag = read(folder, OPENPRINTTAG)?;
    let filamentcolors = read(folder, FILAMENTCOLORS)?;
    let datasheets = read(folder, DATASHEETS)?;
    let catalog = Catalog::from_inputs(&Inputs {
        ofdb: &ofdb,
        openprinttag: openprinttag.as_deref(),
        filamentcolors: filamentcolors.as_deref(),
        datasheets: datasheets.as_deref(),
    })
    .map_err(|error| format!("catalog unreadable: {error}"))?;
    for filament in catalog.strays() {
        tracing::warn!(
            filament,
            "a data sheet names a filament the catalog lacks; it is left out"
        );
    }
    Ok(catalog)
}

/// A file's bytes, or `None` when it is missing.
fn read(folder: &Path, name: &str) -> Result<Option<Vec<u8>>, String> {
    let path = folder.join(name);
    match std::fs::read(&path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == ErrorKind::NotFound => {
            tracing::warn!(path = %path.display(), "catalog missing; it is left out");
            Ok(None)
        }
        Err(error) => Err(format!("catalog {name} unreadable: {error}")),
    }
}

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/filament/catalog", get(overview))
        .route("/api/filament/catalog/filaments", get(search))
        .route("/api/filament/catalog/filaments/{id}", get(filament))
        .route("/api/filament/catalog/colors/{id}", get(color))
}

/// Spools that are not archived, by the catalog color they are.
pub async fn owned(pool: &PgPool) -> Result<Owned, sqlx::Error> {
    let rows: Vec<(String, i64)> = sqlx::query_as(
        "select catalog_id::text, count(*) from spools \
         where archived_at is null and catalog_id is not null group by catalog_id",
    )
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(color, count)| (color, usize::try_from(count).unwrap_or(0)))
        .collect())
}

async fn overview(State(state): State<AppState>) -> Response {
    Json(state.catalog.overview()).into_response()
}

async fn search(
    State(state): State<AppState>,
    UrlQuery(query): UrlQuery<Query>,
) -> Result<Response, Failure> {
    let owned = owned(&state.pool).await?;
    Ok(Json(state.catalog.search(&query, &owned)).into_response())
}

async fn filament(
    State(state): State<AppState>,
    UrlPath(id): UrlPath<String>,
) -> Result<Response, Failure> {
    let Some(filament) = state.catalog.filament(&id) else {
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
    let Some((filament, color)) = state.catalog.color(&id) else {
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
