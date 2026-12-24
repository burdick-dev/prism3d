//! Adding, editing, deleting and ordering places (#123 step 5.4, ADR 0019). AMS units and
//! external holders come from what the printers report, so they are not added here; an AMS can
//! be renamed, and either is deleted only once no printer reports it. A place with spools in it is
//! not deleted: its spools are moved first. A shelf or cabinet is not made smaller while a spool
//! sits in, or has its home in, a column or row it would lose.

use axum::Json;
use axum::extract::Path;
use axum::extract::State;
use axum::extract::rejection::JsonRejection;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::response::Response;
use filament::place::CheckedPlace;
use filament::place::Grid;
use filament::place::PlaceForm;
use filament::place::PlaceKind;
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use crate::AppState;
use crate::Failure;
use crate::history::Change;
use crate::places;
use crate::spool_name::spool_name;

mod store;

/// The id and kind of the place with `code`, locked until `change` ends.
async fn locked(change: &mut Change<'_>, code: &str) -> Result<(Uuid, String), Failure> {
    let found = store::locked(change, &places::normal(code)).await?;
    found.ok_or_else(places::no_place)
}

fn checked(form: PlaceForm, kind: Option<PlaceKind>) -> Result<CheckedPlace, Failure> {
    form.check(kind).map_err(Failure::Refused)
}

pub async fn add(
    State(state): State<AppState>,
    form: Result<Json<PlaceForm>, JsonRejection>,
) -> Result<Response, Failure> {
    let Json(form) = form?;
    let place = checked(form, None)?;
    let code = store::add(&state.pool, &place).await?;
    Ok((StatusCode::CREATED, Json(json!({ "code": code }))).into_response())
}

fn editable(kind: &str) -> Result<PlaceKind, Failure> {
    PlaceKind::parse(kind).ok_or_else(|| {
        Failure::Conflict(match kind {
            "external" => {
                "An external holder is named after its printer. Rename the printer on Printers."
                    .to_string()
            }
            _ => "This place is not changed here.".to_string(),
        })
    })
}

/// Renames the AMS with `id` and `code`, the one thing about it a person changes.
async fn rename(
    mut change: Change<'_>,
    (id, code): (Uuid, String),
    form: PlaceForm,
) -> Result<Response, Failure> {
    let name = form.rename().map_err(Failure::Refused)?;
    store::rename(&mut change, id, name).await?;
    change.commit().await?;
    Ok(Json(json!({ "code": code })).into_response())
}

/// Refuses to delete an AMS or external holder a printer still reports: it would come back.
async fn check_unreported(change: &mut Change<'_>, id: Uuid) -> Result<(), Failure> {
    let reported = store::reported(change, id).await?;
    if reported {
        return Err(Failure::Conflict(
            "A printer reports it, so it would come back. Unplug it or remove the printer first."
                .to_string(),
        ));
    }
    Ok(())
}

/// Refuses to make the place with `id` smaller than `grid` while a spool sits in, or has its
/// home in, a column or row it would lose, and names those spools.
async fn check_size(change: &mut Change<'_>, id: Uuid, grid: Grid) -> Result<(), Failure> {
    let spools = store::spools_losing_space(change, id, grid).await?;
    if spools.is_empty() {
        return Ok(());
    }
    let named: Vec<String> = spools
        .iter()
        .map(|(code, stored)| format!("spool {}", spool_name(code, &stored.0)))
        .collect();
    Err(Failure::Conflict(format!(
        "Move {} first. A spool sits in, or has its home in, a column or row this would remove.",
        named.join(", ")
    )))
}

pub async fn edit(
    State(state): State<AppState>,
    Path(code): Path<String>,
    form: Result<Json<PlaceForm>, JsonRejection>,
) -> Result<Response, Failure> {
    let Json(form) = form?;
    let mut change = state.pool.begin().await?;
    let (id, kind) = locked(&mut change, &code).await?;
    let code = places::normal(&code);
    if kind == "ams" {
        return rename(change, (id, code), form).await;
    }
    let place = checked(form, Some(editable(&kind)?))?;
    if let Some(grid) = place.grid {
        check_size(&mut change, id, grid).await?;
    }
    store::edit(&mut change, id, &place).await?;
    change.commit().await?;
    Ok(Json(json!({ "code": code })).into_response())
}

/// Deletes an empty place. Used up spools that were last in it keep their history, not the
/// place.
pub async fn delete(
    State(state): State<AppState>,
    Path(code): Path<String>,
) -> Result<Response, Failure> {
    let machine = store::is_machine_place(&state.pool, &places::normal(&code)).await?;
    if machine {
        state.reconcile_before_delete().await?;
    }
    let mut change = state.pool.begin().await?;
    let (id, kind) = locked(&mut change, &code).await?;
    if matches!(kind.as_str(), "ams" | "external") {
        check_unreported(&mut change, id).await?;
    } else {
        editable(&kind)?;
    }
    let spools = store::remaining_spools(&mut change, id).await?;
    if spools > 0 {
        return Err(Failure::Conflict(
            "Move its spools first. A place with spools in it is not deleted.".to_string(),
        ));
    }
    if kind == "dryer" {
        check_dryer_empty(&mut change, id).await?;
    }
    store::remove(&mut change, id).await?;
    change.commit().await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

// An empty dryer may still be recording, or waiting for someone to identify
// the spools. Do not lose its state through the settings cascade.
async fn check_dryer_empty(change: &mut Change<'_>, id: Uuid) -> Result<(), Failure> {
    let in_use = store::dryer_in_use(change, id).await?;
    if in_use {
        return Err(Failure::Conflict(
            "This dryer has drying records or a session in progress. It can't be deleted.".into(),
        ));
    }
    Ok(())
}

#[derive(Debug, Deserialize)]
pub struct Order {
    codes: Vec<String>,
}

/// Puts the places in the order given. Places left out keep their place after them.
pub async fn order(
    State(state): State<AppState>,
    form: Result<Json<Order>, JsonRejection>,
) -> Result<Response, Failure> {
    let Json(form) = form?;
    let count = i32::try_from(form.codes.len()).or(Err(Failure::Refused(
        "Too many places to order at once.".to_string(),
    )))?;
    let mut change = state.pool.begin().await?;
    store::shift_places(&mut change, count).await?;
    for (position, code) in (0..count).zip(&form.codes) {
        store::set_order(&mut change, &places::normal(code), position).await?;
    }
    change.commit().await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}
