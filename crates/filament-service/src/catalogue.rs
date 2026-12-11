//! The filament catalogue over HTTP, answered from the Open Filament Database snapshot baked into
//! the image, with how many spools you own of each. Every answer that shows catalogue data
//! carries the database's credit.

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
use filament::catalogue::Catalogue;
use filament::catalogue::Owned;
use filament::catalogue::Query;
use serde_json::json;
use sqlx::PgPool;

use crate::AppState;
use crate::Failure;

/// Reads the snapshot. Without one the catalogue is empty, so the service still starts; a
/// snapshot that cannot be read must stop startup.
pub fn load(path: &Path) -> Result<Catalogue, String> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == ErrorKind::NotFound => {
            tracing::warn!(path = %path.display(), "no filament catalogue snapshot; it is empty");
            return Ok(Catalogue::default());
        }
        Err(error) => return Err(format!("catalogue unreadable: {error}")),
    };
    Catalogue::from_json(&bytes).map_err(|error| format!("catalogue unreadable: {error}"))
}

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/filament/catalogue", get(overview))
        .route("/api/filament/catalogue/filaments", get(search))
        .route("/api/filament/catalogue/filaments/{id}", get(filament))
}

/// Spools that are not archived, by the catalogue colour they are.
pub async fn owned(pool: &PgPool) -> Result<Owned, sqlx::Error> {
    let rows: Vec<(String, i64)> = sqlx::query_as(
        "select catalog_id::text, count(*) from spools \
         where archived_at is null and catalog_id is not null group by catalog_id",
    )
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(colour, count)| (colour, usize::try_from(count).unwrap_or(0)))
        .collect())
}

async fn overview(State(state): State<AppState>) -> Response {
    Json(state.catalogue.overview()).into_response()
}

async fn search(
    State(state): State<AppState>,
    UrlQuery(query): UrlQuery<Query>,
) -> Result<Response, Failure> {
    let owned = owned(&state.pool).await?;
    Ok(Json(state.catalogue.search(&query, &owned)).into_response())
}

async fn filament(
    State(state): State<AppState>,
    UrlPath(id): UrlPath<String>,
) -> Result<Response, Failure> {
    let Some(filament) = state.catalogue.filament(&id) else {
        return Ok(StatusCode::NOT_FOUND.into_response());
    };
    let owned = owned(&state.pool).await?;
    // How many you own of each of its colours, for "You own N" on its colours.
    let mine: Owned = filament
        .colours
        .iter()
        .filter_map(|colour| owned.get_key_value(&colour.id))
        .map(|(colour, count)| (colour.clone(), *count))
        .collect();
    Ok(Json(json!({
        "attribution": state.catalogue.attribution(),
        "filament": filament,
        "owned": mine,
    }))
    .into_response())
}
