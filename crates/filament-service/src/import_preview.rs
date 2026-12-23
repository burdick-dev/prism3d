//! The import preview (#123, step 8): the person sends a file and the app it came from, and the
//! service answers everything the import's four steps show, File, Filaments, Places, and Check
//! and import, without storing anything. The web app keeps the file and the person's choices
//! between steps; the import itself works the same preview out again from the same file.

use axum::Json;
use axum::Router;
use axum::extract::DefaultBodyLimit;
use axum::extract::State;
use axum::extract::rejection::JsonRejection;
use axum::response::IntoResponse;
use axum::response::Response;
use axum::routing::post;
use filament::import::Source;
use filament::import::plan::preview;
use filament::import::read;
use serde::Deserialize;

use crate::AppState;
use crate::Failure;
use crate::import_yours::yours;

/// The largest request: a file of some tens of thousands of spools, as JSON.
pub(crate) const MAX_BODY: usize = 32 * 1024 * 1024;

pub fn routes() -> Router<AppState> {
    Router::new().route(
        "/api/filament/import/preview",
        post(answer).layer(DefaultBodyLimit::max(MAX_BODY)),
    )
}

#[derive(Debug, Deserialize)]
pub struct Form {
    source: Source,
    /// The file's text.
    file: String,
}

/// 200 with the preview, or 422 with the reader's words for a file it could not read.
async fn answer(
    State(state): State<AppState>,
    form: Result<Json<Form>, JsonRejection>,
) -> Result<Response, Failure> {
    let Json(form) = form?;
    let spools = read(form.source, form.file.as_bytes())
        .map_err(|refused| Failure::Refused(refused.message().to_string()))?;
    state.reconcile_moves().await?;
    let mut connection = state.pool.acquire().await?;
    let yours = yours(&mut connection, form.source, state.mode).await?;
    let preview = preview(form.source, &spools, &state.catalog, &yours)?;
    Ok(Json(preview).into_response())
}
