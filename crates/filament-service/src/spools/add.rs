use std::sync::Arc;

use axum::{
    Extension, Json,
    extract::{State, rejection::JsonRejection},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use filament::{
    place::Destination,
    spool::{Checked, NewSpools},
};
use prism3d_contracts::{host::identity_v1::Caller, machines::readiness_v1::PlacementError};
use serde_json::json;
use uuid::Uuid;

use crate::{
    AppState, Failure,
    machines::{self, HeldPlacement},
    moving, places, rfid_tags,
    tag_links::link_tag,
};

use super::{Added, insert_all, prepared};

/// Add stock from the private screen. A workshop slot's proof is optional only
/// for deliberate unconditional inventory actions, not for an RFID add.
pub(super) async fn add(
    State(state): State<AppState>,
    caller: Option<Extension<Arc<Caller>>>,
    headers: HeaderMap,
    form: Result<Json<NewSpools>, JsonRejection>,
) -> Result<Response, Failure> {
    let Json(form) = form?;
    let token = machines::review_header(&headers);
    if token.is_none() && headers.contains_key("x-filament-placement-review") {
        return Err(machines::rejected(PlacementError::Expired));
    }
    let added = add_with_caller(
        &state,
        form,
        None,
        caller.as_ref().map(|caller| caller.0.as_ref()),
        token,
    )
    .await?;
    Ok((StatusCode::CREATED, Json(json!({ "spools": added }))).into_response())
}

/// Adds the spools `form` asks for, for the app and the public API alike, and moves a single one
/// to `spot` in the same change, as a public API client places it.
pub async fn add_spools(
    state: &AppState,
    form: NewSpools,
    spot: Option<&Destination>,
) -> Result<Vec<Added>, Failure> {
    add_with_caller(state, form, spot, None, None).await
}

async fn add_with_caller(
    state: &AppState,
    form: NewSpools,
    spot: Option<&Destination>,
    caller: Option<&Caller>,
    token: Option<Uuid>,
) -> Result<Vec<Added>, Failure> {
    let mut ready = prepared(state, form).await?;
    let mut hold = hold_destination(state, caller, token, &mut ready.spools).await?;
    let mut transaction = state.pool.begin().await?;
    if let Some(hold) = &mut hold {
        hold.check_local(&mut transaction).await?;
    }
    let added = insert_all(&mut transaction, &ready).await?;
    let spools = &ready.spools;
    if let [spool] = added.as_slice() {
        if let Some(tag) = &spools.nfc_tag {
            link_tag(&mut transaction, spool.id, "nfc", tag).await?;
        }
        if let Some(tag) = &spools.rfid_tag {
            link_tag(&mut transaction, spool.id, tag.kind.as_str(), &tag.value).await?;
        }
        if let Some(to) = spot {
            moving::move_to(&mut transaction, &spool.code, to).await?;
        }
    }
    if let Some(hold) = hold {
        hold.commit(transaction).await?;
    } else {
        transaction.commit().await?;
    }
    Ok(added)
}

async fn hold_destination(
    state: &AppState,
    caller: Option<&Caller>,
    token: Option<Uuid>,
    spools: &mut Checked,
) -> Result<Option<HeldPlacement>, Failure> {
    if let Some(tag) = &spools.rfid_tag {
        let hold = rfid_tags::held_tag(state, caller, tag, token).await?;
        let destination = rfid_tags::destination(&hold);
        let requested = spools.place.as_deref().map(places::normal);
        if (requested.is_some() && requested != destination.place)
            || (spools.position.is_some() && spools.position != destination.position)
        {
            return Err(Failure::Conflict(
                "The RFID tag is in a different slot. Choose its current slot.".into(),
            ));
        }
        spools.place = destination.place;
        spools.position = destination.position;
        return Ok(Some(hold));
    }
    match token {
        Some(token) => machines::header_hold(
            state,
            caller,
            spools.place.as_deref(),
            spools.position,
            token,
        )
        .await
        .map(Some),
        None => Ok(None),
    }
}
