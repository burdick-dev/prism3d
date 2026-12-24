//! The import (#123, step 8): the person sends the file again, with the app it came from and
//! their choices from the four steps. The service works the preview out again from the same file
//! and what you have, read in the same transaction, applies the choices, and stores every spool,
//! place and reusable spool type in that transaction: all of them, or none. It never contacts a
//! printer, and never adds a printer or an AMS or puts a spool into one.

use crate::database::{Transaction, query_tx};
use axum::Json;
use axum::Router;
use axum::extract::DefaultBodyLimit;
use axum::extract::State;
use axum::extract::rejection::JsonRejection;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::response::Response;
use axum::routing::post;
use filament::import::ImportedSpool;
use filament::import::Source;
use filament::import::commit::Choices;
use filament::import::commit::commit;
use filament::import::plan::preview;
use filament::import::read;
use sea_query::{Func, Query};
use serde::Deserialize;

use crate::AppState;
use crate::Failure;
use crate::history::Change;
use crate::import_preview::MAX_BODY;
use crate::import_store::Added;
use crate::import_store::store;
use crate::import_yours::yours;

/// Any number, the same for every filament service, so only one import runs at a time. A second
/// one is refused rather than left waiting on a connection; sent again, it skips what the first
/// added.
const IMPORT_LOCK: i64 = 0x494d_504f_5254;

pub fn routes() -> Router<AppState> {
    Router::new().route(
        "/api/filament/import",
        post(import).layer(DefaultBodyLimit::max(MAX_BODY)),
    )
}

#[derive(Debug, Deserialize)]
pub struct Form {
    source: Source,
    /// The file's text, as the preview was sent it.
    file: String,
    #[serde(flatten)]
    choices: Choices,
}

/// 201 with what was added, 422 in words for a file the reader cannot read or a choice that does
/// not fit the preview, or 409 while another import runs, and then nothing is stored.
async fn import(
    State(state): State<AppState>,
    form: Result<Json<Form>, JsonRejection>,
) -> Result<Response, Failure> {
    let Json(form) = form?;
    let spools = read(form.source, form.file.as_bytes())
        .map_err(|refused| Failure::Refused(refused.message().to_string()))?;
    let mut transaction = state.pool.begin().await?;
    match apply(&mut transaction, &state, &form, &spools).await {
        Ok(added) => {
            transaction.commit().await?;
            Ok((StatusCode::CREATED, Json(added)).into_response())
        }
        // Rolled back before answering, so the import's lock is free for the next one at once.
        Err(failure) => {
            transaction.rollback().await?;
            Err(failure)
        }
    }
}

/// Stores `spools` as `form` chooses, in `transaction`, while holding the import's lock.
async fn apply(
    transaction: &mut Change<'_>,
    state: &AppState,
    form: &Form,
    spools: &[ImportedSpool],
) -> Result<Added, Failure> {
    only_import(transaction).await?;
    let yours = yours(transaction, form.source, state.mode).await?;
    let preview = preview(form.source, spools, &state.catalog, &yours)?;
    let commit = commit(spools, &preview, &form.choices, &yours, &state.catalog)?;
    store(transaction, form.source, &commit).await
}

/// Takes the import's lock for `transaction`, or refuses while another import holds it.
async fn only_import(transaction: &mut Transaction<'_>) -> Result<(), Failure> {
    if transaction.engine() == crate::Engine::Sqlite {
        // The immediate transaction already holds the only writer reservation.
        return Ok(());
    }
    let ours: bool = query_tx!(
        transaction,
        Query::select().expr(Func::cust("pg_try_advisory_xact_lock").arg(IMPORT_LOCK)),
        query_scalar_with,
        fetch_one
    )?;
    ours.then_some(()).ok_or_else(|| {
        Failure::Conflict("Another import is running. Try again when it finishes.".to_string())
    })
}
