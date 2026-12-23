//! Linking a printer's RFID tag to a spool you already have (#123 step 7, #12; Figma 267:2640).
//! A spool added by hand has no RFID tag, because only a printer can read one, so a slot whose
//! tag no spool has can be linked to one of your spools without a tag instead of adding it again.
//!
//! Every link holds the exact Machines report through the Filament-local commit.

use std::sync::Arc;

use axum::Extension;
use axum::Json;
use axum::Router;
use axum::extract::Path;
use axum::extract::State;
use axum::extract::rejection::JsonRejection;
use axum::http::HeaderMap;
use axum::response::IntoResponse;
use axum::response::Response;
use axum::routing::get;
use axum::routing::post;
use filament::catalog::Catalog;
use filament::catalog::Family;
use filament::place::Destination;
use filament::spool::CheckedTag;
use filament::spool::RfidTag;
use filament::spool_code::SpoolCode;
use prism3d_contracts::{
    host::identity_v1::Caller,
    machines::{
        ReportedTag,
        readiness_v1::{PlacementError, PlacementRequirement},
    },
};
use serde::Serialize;
use serde_json::json;
use uuid::Uuid;

use crate::AppState;
use crate::Failure;
use crate::details::entry;
use crate::displace::{Confirmed, Expected};
use crate::finishing;
use crate::history;
use crate::history::Change;
use crate::machines::{HeldPlacement, SelectedSlot, rejected, review_header, wired};
use crate::moving;
use crate::my_spools;
use crate::tag_links::link_tag;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/filament/spools/untagged", get(untagged))
        .route("/api/filament/spools/{code}/rfid-tag", post(link))
        .route("/api/filament/rfid-tags/unlinked", get(unlinked))
}

pub(crate) async fn held_tag(
    state: &AppState,
    caller: Option<&Caller>,
    tag: &CheckedTag,
    token: Option<Uuid>,
) -> Result<HeldPlacement, Failure> {
    let (machines, caller) = wired(state, caller)?;
    state.reconcile_moves().await?;
    let slot = &tag.slot;
    let selected = SelectedSlot::by_slot(
        &state.pool,
        slot.printer,
        slot.unit_id,
        slot.slot,
        slot.holder.as_deref(),
    )
    .await?
    .ok_or_else(|| rejected(PlacementError::TargetMissing))?;
    let tag = ReportedTag {
        kind: tag.kind.as_str().to_owned(),
        value: tag.value.clone(),
    };
    machines
        .screen_hold(
            caller,
            selected,
            PlacementRequirement::ReportedTag(&tag),
            token,
            None,
        )
        .await
}

pub(crate) fn destination(hold: &HeldPlacement) -> Destination {
    Destination {
        place: Some(hold.selected().code.clone()),
        position: hold.selected().inventory_position(),
        ..Destination::default()
    }
}

/// Links the RFID tag a printer reads in a slot to the spool, which has none: from the slot's
/// "Which of your spools is this?" or the spool's Link from slot.
async fn link(
    State(state): State<AppState>,
    Path(code): Path<SpoolCode>,
    caller: Option<Extension<Arc<Caller>>>,
    headers: HeaderMap,
    form: Result<Json<Confirmed<RfidTag>>, JsonRejection>,
) -> Result<Response, Failure> {
    let Json(Confirmed { form, expected }) = form?;
    let tag = form
        .checked()
        .ok_or_else(|| Failure::Refused("Choose the slot whose tag to link.".to_string()))?;
    let mut hold = held_tag(
        &state,
        caller.as_ref().map(|caller| caller.0.as_ref()),
        &tag,
        review_header(&headers),
    )
    .await?;
    let mut change = state.pool.begin().await?;
    let destination = destination(&hold);
    let outcome = async {
        hold.check_local(&mut change).await?;
        link_spool(&mut change, &destination, &code, &tag, expected).await
    }
    .await;
    hold.finish(change, outcome).await?;
    finishing::answer(&state, &code).await
}

async fn link_spool(
    change: &mut Change<'_>,
    destination: &Destination,
    code: &str,
    tag: &CheckedTag,
    expected: Option<Expected>,
) -> Result<(), Failure> {
    if let Some(expected) = expected {
        expected.check(change, destination, code).await?;
    }
    let spool = history::current(change, code).await?;
    spool.in_use()?;
    let tagged: bool = sqlx::query_scalar(
        "select exists (select 1 from spool_tags where spool_id = $1 and kind <> 'nfc' \
         and released_at is null)",
    )
    .bind(spool.id)
    .fetch_one(&mut **change)
    .await?;
    if tagged {
        return Err(Failure::Conflict(
            "This spool already has an RFID tag. Remove it first.".to_string(),
        ));
    }
    link_tag(change, spool.id, tag.kind.as_str(), &tag.value).await?;
    let detail = json!({ "kind": tag.kind.as_str(), "value": &tag.value });
    history::record(change, spool.id, "tag_added", detail).await?;
    // This is a person's placement, not a replay of a possibly already consumed report.
    moving::place_it(change, spool.id, destination).await
}

/// A spool in use without an RFID tag, which a slot's tag could be linked to.
#[derive(Debug, Serialize)]
struct Untagged {
    code: String,
    /// The catalog color its copy was taken from, or `null` while it has no copy.
    color_id: Option<String>,
    /// "Orange PLA Basic", from its copy, or `null` while it has none.
    name: Option<String>,
    /// Where it is, as a person reads it: "Cube shelf, column 3, row 1"; `null` when not placed.
    place: Option<String>,
    remaining_grams: f64,
}

/// Your spools in use without an RFID tag, in the order they were added.
async fn untagged(State(state): State<AppState>) -> Result<Response, Failure> {
    state.reconcile_moves().await?;
    let mut spools = Vec::new();
    for row in my_spools::rows(&state.pool).await? {
        if row.has_rfid {
            continue;
        }
        let entry = entry(&row.details);
        spools.push(Untagged {
            code: row.code.clone(),
            color_id: entry.as_ref().map(|entry| entry.color.id.clone()),
            name: entry.map(|entry| format!("{} {}", entry.color.name, entry.filament.name)),
            place: row.place_path,
            remaining_grams: row.remaining_grams,
        });
    }
    Ok(Json(json!({ "spools": spools })).into_response())
}

#[derive(Debug, sqlx::FromRow)]
struct Row {
    place_id: Uuid,
    printer: Uuid,
    unit_id: Option<i32>,
    position: i32,
    holder: String,
    kind: String,
    value: String,
    place: String,
    placed: Option<String>,
    material: Option<String>,
    color: Option<String>,
    brand: Option<String>,
    product: Option<String>,
}

/// A slot whose RFID tag none of your spools has, with what links its tag.
#[derive(Debug, Serialize)]
struct Unlinked {
    printer: Uuid,
    /// For a slot in an AMS: the printer's id for the unit and the slot's number in it.
    unit_id: Option<i32>,
    slot: Option<i32>,
    /// For an external holder: the holder as the printer service keys it.
    holder: Option<String>,
    kind: String,
    value: String,
    /// The AMS or external holder: "H2D A", or "H2D External left".
    place: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    placed: Option<String>,
    /// The position in that AMS; `null` on an external holder.
    position: Option<i32>,
    /// What the printer reports, as a person reads it: "Orange PLA Basic".
    filament: Option<String>,
    brand: Option<String>,
    placement_review: Option<Uuid>,
}

/// The slots of attached AMS units and external holders that read an RFID tag no spool has, in
/// the order of Places.
async fn unlinked(
    State(state): State<AppState>,
    caller: Option<Extension<Arc<Caller>>>,
) -> Result<Response, Failure> {
    state.reconcile_moves().await?;
    let rows: Vec<Row> = sqlx::query_as(
        "select p.id as place_id, pp.printer_id as printer, pp.unit_id, pp.position, pp.holder, pp.tag_kind as kind, \
         upper(btrim(pp.tag)) as value, place_name(p.name, p.label, pr.name) as place, \
         (select s.code from spools s where s.place_id = p.id and s.archived_at is null \
             and s.position is not distinct from (case when p.kind = 'ams' then pp.position end) \
             order by s.placed_at desc, s.number limit 1) as placed, \
         pp.material, pp.color, pp.brand, pp.product \
         from filament_slot_display pp join filament_machine_display pr on pr.id = pp.printer_id \
         join places p on p.id = pp.place_id \
         where pp.loaded and btrim(pp.tag) <> '' \
         and not exists (select 1 from spool_tags t where t.kind = pp.tag_kind \
             and t.value = upper(btrim(pp.tag)) and t.released_at is null) \
         order by p.position, lower(place_name(p.name, p.label, pr.name)), pp.position",
    )
    .fetch_all(&state.pool)
    .await?;
    let mut reviews = std::collections::HashMap::new();
    if let (Some(machines), Some(caller)) = (&state.machines, &caller) {
        let slots = SelectedSlot::all(&state.pool)
            .await?
            .into_iter()
            .filter(|slot| {
                rows.iter().any(|row| {
                    row.place_id == slot.place_id
                        && row.unit_id.map(|_| row.position) == slot.inventory_position()
                })
            })
            .collect::<Vec<_>>();
        let tokens = machines
            .screen_reviews(&state.pool, &caller.0, &slots)
            .await;
        for (slot, token) in slots.into_iter().zip(tokens) {
            reviews.insert((slot.place_id, slot.inventory_position()), token);
        }
    }
    let mut slots = Vec::new();
    for row in rows {
        let in_ams = row.unit_id.is_some();
        let position = in_ams.then_some(row.position);
        slots.push(Unlinked {
            filament: described(&state.catalog, &row)?,
            printer: row.printer,
            unit_id: row.unit_id,
            slot: in_ams.then_some(row.position),
            holder: (!in_ams).then(|| row.holder.clone()),
            kind: row.kind,
            value: row.value,
            place: row.place,
            placed: row.placed,
            position,
            brand: row.brand,
            placement_review: reviews.remove(&(row.place_id, position)).flatten(),
        });
    }
    Ok(Json(json!({ "slots": slots })).into_response())
}

/// "Orange PLA Basic": the catalog's color and product when the brand's product matches, else the
/// color's family and the product or material the printer reports.
fn described(catalog: &Catalog, row: &Row) -> Result<Option<String>, filament::catalog::Error> {
    if let (Some(brand), Some(product), Some(hex)) = (&row.brand, &row.product, &row.color)
        && let Some(entry) = catalog.slot_color(brand, product, hex)?
    {
        return Ok(Some(format!(
            "{} {}",
            entry.color.name, entry.filament.name
        )));
    }
    let family = row
        .color
        .as_deref()
        .and_then(Family::of_hex)
        .map(|family| family.name().to_string());
    let words: Vec<String> = family
        .into_iter()
        .chain(row.product.clone().or_else(|| row.material.clone()))
        .collect();
    Ok((!words.is_empty()).then(|| words.join(" ")))
}
