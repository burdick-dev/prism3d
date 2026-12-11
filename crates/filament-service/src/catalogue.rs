//! The filament catalogue over HTTP, answered from the Open Filament Database snapshot baked into
//! the image. Every answer that shows catalogue data carries the database's credit.

use std::io::ErrorKind;
use std::path::Path;
use std::sync::Arc;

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
use filament::catalogue::Query;
use serde_json::json;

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

pub fn routes() -> Router<Arc<Catalogue>> {
    Router::new()
        .route("/api/filament/catalogue", get(overview))
        .route("/api/filament/catalogue/filaments", get(search))
        .route("/api/filament/catalogue/filaments/{id}", get(filament))
}

async fn overview(State(catalogue): State<Arc<Catalogue>>) -> Response {
    Json(catalogue.overview()).into_response()
}

async fn search(
    State(catalogue): State<Arc<Catalogue>>,
    UrlQuery(query): UrlQuery<Query>,
) -> Response {
    Json(catalogue.search(&query)).into_response()
}

async fn filament(
    State(catalogue): State<Arc<Catalogue>>,
    UrlPath(id): UrlPath<String>,
) -> Response {
    match catalogue.filament(&id) {
        Some(filament) => Json(json!({
            "attribution": catalogue.attribution(),
            "filament": filament,
        }))
        .into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}
