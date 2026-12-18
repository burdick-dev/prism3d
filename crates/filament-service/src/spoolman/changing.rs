//! Changing a spool through the Spoolman-compatible API (ADR 0014): `PATCH /spool/{spool_id}`,
//! as a person changes it in Prism3D, each through the public filament API's own operation. A
//! location moves it, a remaining or used weight is a weighing, the initial and empty weights,
//! price, lot and comment are an edit, and `archived` marks it used up or brings it back.
//! Everything sent is read and checked before anything changes; then it is brought back, edited,
//! weighed, moved and used up, in that order.

use axum::body::Bytes;
use axum::extract::Path;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::Response;
use filament::place::Destination;
use filament::spool_change::Weighing;
use rust_decimal::Decimal;
use serde_json::Value;

use super::about::place_named;
use super::form::Fields;
use super::form::answered;
use super::form::decimal;
use super::form::flag_at;
use super::form::grams_at;
use super::form::object;
use super::form::refused_key;
use super::form::text_at;
use super::lifecycle::SET_BY_PRISM3D;
use super::lifecycle::either;
use super::message;
use super::spools::spool_at;
use super::usage::shown;
use crate::AppState;
use crate::Failure;
use crate::edit;
use crate::finishing;
use crate::history;
use crate::moving;
use crate::public_api::spool_reads;

const FILAMENT: &str = "Prism3D does not change a spool's filament_id. Link it to another color \
                        in Prism3D, where each value is confirmed.";

/// What a client asks to change. `Some(None)` clears a value.
#[derive(Debug, Default, PartialEq)]
struct Changes {
    location: Option<Option<String>>,
    remaining: Option<Decimal>,
    used: Option<Decimal>,
    initial: Option<Decimal>,
    empty: Option<Decimal>,
    price: Option<Option<Decimal>>,
    lot: Option<Option<String>>,
    comment: Option<Option<String>>,
    archived: Option<bool>,
}

impl Changes {
    /// Whether it changes what Edit changes.
    fn edits(&self) -> bool {
        self.initial.is_some()
            || self.empty.is_some()
            || self.price.is_some()
            || self.lot.is_some()
            || self.comment.is_some()
    }

    /// What it says is left on a spool that started with `starting`, if it says.
    fn left(&self, starting: Decimal) -> Option<Decimal> {
        let starting = self.initial.unwrap_or(starting);
        self.remaining
            .or_else(|| self.used.map(|used| (starting - used).max(Decimal::ZERO)))
    }
}

fn grams(fields: &Fields, name: &str) -> Result<Option<Decimal>, Response> {
    grams_at(fields, name)?.map(decimal).transpose()
}

/// What `fields` ask to change on `spool`, as this API shows it.
fn changes(fields: &Fields, spool: &Value) -> Result<Changes, Response> {
    let shown = |name: &str| spool.get(name).cloned().unwrap_or(Value::Null);
    refused_key(fields, "filament_id", &spool["filament"]["id"], FILAMENT)?;
    for name in ["first_used", "last_used", "extra"] {
        refused_key(fields, name, &shown(name), SET_BY_PRISM3D)?;
    }
    let price = match fields.get("price") {
        Some(Value::Null) => Some(None),
        _ => grams(fields, "price")?.map(Some),
    };
    let changes = Changes {
        location: text_at(fields, "location", 64)?,
        remaining: grams(fields, "remaining_weight")?,
        used: grams(fields, "used_weight")?,
        initial: grams(fields, "initial_weight")?,
        empty: grams(fields, "spool_weight")?,
        price,
        lot: text_at(fields, "lot_nr", 64)?,
        comment: text_at(fields, "comment", 1024)?,
        archived: flag_at(fields, "archived")?,
    };
    if changes.remaining.is_some() && changes.used.is_some() {
        return Err(either());
    }
    Ok(changes)
}

/// Changes the spool, and answers it as it is afterwards.
pub async fn change(
    State(state): State<AppState>,
    Path(id): Path<String>,
    body: Bytes,
) -> Result<Response, Failure> {
    let (number, code, spool) = match spool_at(&state.pool, &id).await? {
        Ok(spool) => spool,
        Err(refused) => return Ok(refused),
    };
    let changes = match object(&body).and_then(|fields| changes(&fields, &spool)) {
        Ok(changes) => changes,
        Err(refused) => return Ok(refused),
    };
    let steps = match plan(&state, &code, &changes).await? {
        Ok(steps) => steps,
        Err(refused) => return Ok(refused),
    };
    if let Err(failure) = make(&state, &code, &changes, steps).await {
        return answered(failure);
    }
    shown(&state, number).await
}

/// What changing the spool `code` will do, or the answer to a change it can't make: a place that
/// is not known, or a price for a spool with no currency to keep it in.
async fn plan(
    state: &AppState,
    code: &str,
    changes: &Changes,
) -> Result<Result<Steps, Response>, sqlx::Error> {
    let Some(read) = spool_reads::read(&state.pool, &[code.to_string()])
        .await?
        .pop()
    else {
        return Ok(Err(message(
            StatusCode::NOT_FOUND,
            "No spool has that code.",
        )));
    };
    let row = &read.row;
    let destination = match moved_to(state, changes, row.place_name.as_deref()).await? {
        Ok(destination) => destination,
        Err(refused) => return Ok(Err(refused)),
    };
    if matches!(changes.price, Some(Some(_))) && row.currency.is_none() {
        return Ok(Err(message(
            StatusCode::BAD_REQUEST,
            "Prism3D keeps a price with its currency, and this spool has none. Add its price in \
             Prism3D first.",
        )));
    }
    let starting = decimal(row.starting_grams).unwrap_or_default();
    Ok(Ok(Steps {
        left: changes.left(starting),
        archived: row.archived_at.is_some(),
        destination,
    }))
}

/// Where a change of location moves the spool: `None` when it stays, a destination with no place
/// to take it out of every place, or the 400 for a name that is not one place's.
async fn moved_to(
    state: &AppState,
    changes: &Changes,
    now: Option<&str>,
) -> Result<Result<Option<Destination>, Response>, sqlx::Error> {
    let Some(location) = &changes.location else {
        return Ok(Ok(None));
    };
    let same = match (location.as_deref(), now) {
        (Some(asked), Some(now)) => asked.trim().eq_ignore_ascii_case(now.trim()),
        (None, None) => true,
        _ => false,
    };
    if same {
        return Ok(Ok(None));
    }
    Ok(place_named(&state.pool, location.as_deref())
        .await?
        .map(|place| {
            Some(Destination {
                place,
                column: None,
                row: None,
                position: None,
            })
        }))
}

/// What the change does, worked out before it starts.
struct Steps {
    left: Option<Decimal>,
    archived: bool,
    destination: Option<Destination>,
}

/// Brings the spool back, edits, weighs, moves and uses it up, as `changes` asks.
async fn make(
    state: &AppState,
    code: &str,
    changes: &Changes,
    steps: Steps,
) -> Result<(), Failure> {
    let mut left = steps.left;
    if changes.archived == Some(false) && steps.archived {
        let remaining = left.take().ok_or_else(|| {
            Failure::Refused(
                "Send remaining_weight or used_weight with archived false: Prism3D asks what is \
                 left when a spool is brought back."
                    .to_string(),
            )
        })?;
        let weighing = Weighing {
            scale_grams: None,
            remaining_grams: Some(remaining),
        };
        finishing::bring_back(state, code, &weighing).await?;
    }
    if changes.edits() {
        edit(state, code, changes).await?;
    }
    if let Some(remaining) = left {
        let weighing = Weighing {
            scale_grams: None,
            remaining_grams: Some(remaining),
        };
        finishing::weigh_spool(state, code, &weighing, false).await?;
    }
    if let Some(destination) = &steps.destination {
        moving::move_spool(state, code, destination).await?;
    }
    if changes.archived == Some(true) && !steps.archived {
        finishing::mark_used_up(state, code).await?;
    }
    Ok(())
}

/// The same edit as Edit: the spool's form as stored, with what `changes` sets.
async fn edit(state: &AppState, code: &str, changes: &Changes) -> Result<(), Failure> {
    let mut change = state.pool.begin().await?;
    history::current(&mut change, code).await?;
    let mut form = edit::stored(&mut change, code).await?;
    if let Some(initial) = changes.initial {
        form.starting_weight_grams = initial;
    }
    if let Some(empty) = changes.empty {
        form.empty_spool_weight_grams = Some(empty);
    }
    match changes.price {
        Some(None) => (form.price, form.currency) = (None, None),
        Some(Some(price)) => form.price = Some(price),
        None => {}
    }
    if let Some(lot) = &changes.lot {
        form.lot = lot.clone();
    }
    if let Some(comment) = &changes.comment {
        form.notes = comment.clone();
    }
    edit::apply(&mut change, code, form).await?;
    change.commit().await?;
    Ok(())
}

#[cfg(test)]
mod tests;
