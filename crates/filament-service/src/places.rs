//! The Places page and one place (#123 step 5.4, ADR 0019). The AMS units and external holders the
//! workshop's printers report are places, added here when Places is read; every read names an
//! external holder after its printer as the printer is named now. Archived spools are left out.

use std::collections::HashMap;
use std::sync::Arc;

use axum::Json;
use axum::extract::Path;
use axum::extract::State;
use axum::response::IntoResponse;
use axum::response::Response;
use chrono::DateTime;
use chrono::Utc;
use prism3d_contracts::host::identity_v1::Caller;
use serde::Serialize;
use serde_json::json;
use uuid::Uuid;

use crate::AppState;
use crate::Failure;
use crate::details::entry;
use crate::drying;
use crate::my_spools::ColorName;
use crate::my_spools::FilamentName;
use crate::my_spools::Row;
use crate::my_spools::rows;
use crate::my_spools::running_low;
use crate::my_spools::shelf;
use crate::printer_places::attached;
use crate::printer_places::current_holder;
use crate::printer_places::shown_holder;
use crate::reported;
use crate::reported::PrinterSlots;

/// A spool as a place card shows it.
#[derive(Debug, Serialize)]
pub struct Chip {
    id: Uuid,
    code: String,
    color: Option<ColorName>,
    filament: Option<FilamentName>,
    remaining_grams: f64,
    starting_grams: f64,
    running_low: bool,
    /// Its column and row on a shelf or cabinet, when it has a spot.
    column: Option<i32>,
    row: Option<i32>,
    /// Its position in an AMS, when it has one.
    position: Option<i32>,
    /// A spool with an active RFID tag cannot be linked to another one.
    has_rfid: bool,
    /// Where Return puts it, as a person reads it, when it has a home.
    home: Option<String>,
    /// For a spool in no place, the place and spot its last move took it out of, and when.
    taken_out: Option<TakenOut>,
}

#[derive(Debug, Serialize)]
pub struct TakenOut {
    /// As a person reads it: "H2D A, position 3".
    from: String,
    at: DateTime<Utc>,
}

#[derive(Debug, sqlx::FromRow)]
struct PlaceRow {
    id: Uuid,
    code: String,
    name: String,
    kind: String,
    column_count: Option<i32>,
    row_count: Option<i32>,
    dehumidifier: bool,
    position: i32,
    printer_id: Option<Uuid>,
    printer_name: Option<String>,
    printer_model: Option<String>,
    label: Option<String>,
    unit_model: Option<String>,
    position_count: Option<i32>,
    attached: bool,
    printer_offline: Option<bool>,
    job_state: Option<String>,
}

/// The printer an AMS or external holder is part of: attached to now, or for an AMS that is not
/// attached, the one it was last on. `None` once the workshop no longer has it.
#[derive(Debug, Serialize)]
pub struct Printer {
    id: Uuid,
    name: String,
    model: Option<String>,
    /// Whether the printer service last found it offline.
    offline: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    job_state: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct PlaceCard {
    /// What names it in every request and answer, its page address and its label, such as `R7K`.
    code: String,
    name: String,
    kind: String,
    /// For a shelf or cabinet, how many columns stand side by side and how many rows each has.
    columns: Option<i32>,
    rows: Option<i32>,
    /// Whether a cabinet has an active dehumidifier.
    dehumidifier: bool,
    position: i32,
    /// For an AMS or external holder, its printer.
    printer: Option<Printer>,
    /// For an external holder, its name on the printer, such as "External left".
    label: Option<String>,
    /// For an AMS, its model, such as "AMS 2 Pro", and how many positions it has.
    unit_model: Option<String>,
    positions: Option<i32>,
    /// Whether this AMS or external holder belongs to a current printer connection.
    attached: bool,
    /// For a dryer, when its latest drying run started.
    last_dried: Option<DateTime<Utc>>,
    #[serde(flatten)]
    slots: PrinterSlots,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    placement_reviews: Vec<SlotReview>,
    spools: Vec<Chip>,
}

#[derive(Debug, Serialize)]
struct SlotReview {
    position: Option<i32>,
    token: Uuid,
}

fn chip(row: &Row) -> Chip {
    let found = entry(&row.details);
    Chip {
        id: row.id,
        code: row.code.clone(),
        color: found.as_ref().map(|entry| ColorName::from(&entry.color)),
        filament: found
            .as_ref()
            .map(|entry| FilamentName::from(&entry.filament)),
        remaining_grams: row.remaining_grams,
        starting_grams: row.starting_grams,
        running_low: running_low(row.remaining_grams, row.starting_grams),
        column: row.spot_column,
        row: row.spot_row,
        position: row.position,
        has_rfid: row.has_rfid,
        home: row.home_path.clone(),
        taken_out: match (&row.left_from, row.left_at) {
            (Some(from), Some(at)) => Some(TakenOut {
                from: from.clone(),
                at,
            }),
            _ => None,
        },
    }
}

/// Every place in your order, then by name. An external holder is left out once its printer no
/// longer reports it and nothing is in it.
async fn place_rows(state: &AppState) -> Result<Vec<PlaceRow>, sqlx::Error> {
    if !state.mode.has_printers() {
        return sqlx::query_as(
            "select id, code, name, kind, column_count, row_count, dehumidifier, position, \
             printer_id, null::text as printer_name, null::text as printer_model, label, \
             unit_model, position_count, false as attached, false as printer_offline, \
             null::text as job_state from places where kind in ('shelf', 'cabinet', 'dryer') \
             order by position, lower(name), id",
        )
        .fetch_all(&state.pool)
        .await;
    }
    sqlx::query_as(concat!(
        "select p.id, p.code, place_name(p.name, p.label, pr.name) as name, p.kind, \
         p.column_count, p.row_count, p.dehumidifier, p.position, p.printer_id, pr.name as printer_name, \
         pr.model as printer_model, p.label, p.unit_model, p.position_count, ",
        attached!(),
        " or ",
        current_holder!(),
        " as attached, pr.status is not distinct from 'unavailable' as printer_offline, pr.job_state \
         from places p left join filament_machine_display pr on pr.id = p.printer_id \
         where p.kind in ('shelf', 'cabinet', 'dryer', 'ams') or (p.kind = 'external' and ",
        shown_holder!(),
        ") order by p.position, lower(place_name(p.name, p.label, pr.name)), p.id",
    ))
    .fetch_all(&state.pool)
    .await
}

/// Places with the spools in each, and the spools in none.
pub async fn overview(
    State(state): State<AppState>,
    axum::Extension(access): axum::Extension<crate::access::Inventory>,
    caller: Option<axum::Extension<Arc<Caller>>>,
) -> Result<Response, Failure> {
    if access.can_edit {
        state.reconcile_moves().await?;
    }
    let places = place_rows(&state).await?;
    let mut slots = if state.mode.has_printers() {
        reported::by_place(&state.pool, &state.catalog).await?
    } else {
        HashMap::new()
    };
    let last_dried = drying::last_dried(&state.pool).await?;
    let mut by_place: HashMap<Uuid, Vec<Chip>> = HashMap::new();
    let mut not_placed = Vec::new();
    for row in rows(&state.pool).await? {
        let chip = chip(&row);
        match row.place_id {
            Some(place) => by_place.entry(place).or_default().push(chip),
            None => not_placed.push(chip),
        }
    }
    let mut reviews = if access.can_edit {
        slot_reviews(&state, caller.as_ref().map(|caller| caller.0.as_ref())).await?
    } else {
        HashMap::new()
    };
    let places: Vec<PlaceCard> = places
        .into_iter()
        .map(|place| PlaceCard {
            spools: by_place.remove(&place.id).unwrap_or_default(),
            last_dried: last_dried.get(&place.id).copied(),
            slots: slots.remove(&place.id).unwrap_or_default(),
            placement_reviews: reviews.remove(&place.id).unwrap_or_default(),
            printer: printer(&place),
            code: place.code,
            name: place.name,
            kind: place.kind,
            columns: place.column_count,
            rows: place.row_count,
            dehumidifier: place.dehumidifier,
            position: place.position,
            label: place.label,
            unit_model: place.unit_model,
            positions: place.position_count,
            attached: place.attached,
        })
        .collect();
    Ok(Json(json!({ "places": places, "not_placed": not_placed })).into_response())
}

async fn slot_reviews(
    state: &AppState,
    caller: Option<&Caller>,
) -> Result<HashMap<Uuid, Vec<SlotReview>>, sqlx::Error> {
    let mut by_place = HashMap::<_, Vec<_>>::new();
    let (Some(machines), Some(caller)) = (&state.machines, caller) else {
        return Ok(by_place);
    };
    let slots = crate::machines::SelectedSlot::all(&state.pool).await?;
    let tokens = machines.screen_reviews(&state.pool, caller, &slots).await;
    for (slot, token) in slots.into_iter().zip(tokens) {
        if let Some(token) = token {
            by_place.entry(slot.place_id).or_default().push(SlotReview {
                position: slot.inventory_position(),
                token,
            });
        }
    }
    Ok(by_place)
}

fn printer(place: &PlaceRow) -> Option<Printer> {
    Some(Printer {
        id: place.printer_id?,
        name: place.printer_name.clone()?,
        model: place.printer_model.clone(),
        offline: place.printer_offline.unwrap_or(false),
        job_state: place.job_state.clone(),
    })
}

#[derive(Debug, sqlx::FromRow)]
struct OnePlace {
    id: Uuid,
    code: String,
    name: String,
    kind: String,
    column_count: Option<i32>,
    row_count: Option<i32>,
    dehumidifier: bool,
}

/// A place's code as a person types or scans it, in capitals, so `r7k` finds `R7K`.
pub fn normal(code: &str) -> String {
    code.trim().to_ascii_uppercase()
}

/// The refusal for a code no place has.
pub fn no_place() -> Failure {
    Failure::NotFound("No place has that code.".to_string())
}

/// The id of the place with `code`, in any case. The id stays inside the service: requests and
/// answers name a place by its code (ADR 0021).
pub async fn id_of(
    executor: impl sqlx::PgExecutor<'_>,
    code: &str,
) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar("select id from places where code = $1")
        .bind(normal(code))
        .fetch_optional(executor)
        .await
}

/// The id of the place with `code`, or the refusal that no place has it.
pub async fn known(executor: impl sqlx::PgExecutor<'_>, code: &str) -> Result<Uuid, Failure> {
    id_of(executor, code).await?.ok_or_else(no_place)
}

/// One place, by its code: My spools for the spools in it.
pub async fn one(
    State(state): State<AppState>,
    Path(code): Path<String>,
    axum::Extension(access): axum::Extension<crate::access::Inventory>,
) -> Result<Response, Failure> {
    let visible = crate::my_spools::visible_rows(&state, access).await?;
    let id = known(&state.pool, &code).await?;
    let place: Option<OnePlace> = sqlx::query_as(
        "select id, code, name, kind, column_count, row_count, dehumidifier \
         from filament_places where id = $1",
    )
    .bind(id)
    .fetch_optional(&state.pool)
    .await?;
    let place = place.ok_or_else(no_place)?;
    let rows: Vec<Row> = visible
        .into_iter()
        .filter(|row| row.place_id == Some(id))
        .collect();
    let shelf = shelf(rows, &state.catalog);
    let last_dried = drying::last_dried(&state.pool).await?.remove(&place.id);
    Ok(Json(json!({
        "place": {
            "code": place.code,
            "name": place.name,
            "kind": place.kind,
            "path": place.name,
            "columns": place.column_count,
            "rows": place.row_count,
            "dehumidifier": place.dehumidifier,
            "last_dried": last_dried,
        },
        "shelf": shelf,
    }))
    .into_response())
}
