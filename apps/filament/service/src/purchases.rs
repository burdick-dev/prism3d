//! Storing a purchase reviewed from its invoice (ADR 0026, #361): every spool the person kept, with
//! the order's details and its price, in one change, so a failure adds none. Spools that arrived
//! go to the place chosen; the rest are added On order.

use axum::Json;
use axum::Router;
use axum::extract::State;
use axum::extract::rejection::JsonRejection;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::response::Response;
use axum::routing::post;
use filament::invoice::Purchase;
use filament::place::Destination;
use serde_json::json;

use crate::AppState;
use crate::Failure;
use crate::history::Change;
use crate::moving;
use crate::spools::Added;
use crate::spools::insert_all;
use crate::spools::prepared;

pub fn routes() -> Router<AppState> {
    Router::new().route("/api/filament/invoices/import", post(import))
}

/// 201 with the new spools' codes, in line order.
async fn import(
    State(state): State<AppState>,
    form: Result<Json<Purchase>, JsonRejection>,
) -> Result<Response, Failure> {
    let Json(purchase) = form?;
    let added = store(&state, &purchase).await?;
    Ok((StatusCode::CREATED, Json(json!({ "spools": added }))).into_response())
}

/// Adds the purchase's spools, all or none, and puts those that arrived in their place.
pub async fn store(state: &AppState, purchase: &Purchase) -> Result<Vec<Added>, Failure> {
    if let Some(text) = purchase.refusal() {
        return Err(Failure::Refused(text));
    }
    let mut ready = Vec::new();
    for form in purchase.new_spools() {
        ready.push(prepared(state, form).await?);
    }
    let mut change = state.pool.begin().await?;
    let mut added = Vec::new();
    for spools in &ready {
        added.extend(insert_all(&mut change, spools).await?);
    }
    put_away(&mut change, &added, purchase.to.as_ref()).await?;
    change.commit().await?;
    Ok(added)
}

/// Moves each spool added to `to`, the place they arrived at; none for spools on order.
async fn put_away(
    change: &mut Change<'_>,
    added: &[Added],
    to: Option<&Destination>,
) -> Result<(), Failure> {
    let Some(to) = to else {
        return Ok(());
    };
    moving::check_room(change, to, added.len()).await?;
    for spool in added {
        moving::place_it(change, spool.id, to).await?;
    }
    Ok(())
}
