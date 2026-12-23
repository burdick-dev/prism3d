//! What the filament service knows about a spool a printer reports in a slot (#12; Figma
//! 222:1219 and 223:3426): the spool that has the slot's RFID tag, the catalog color the printer's
//! description matches, and the place the slot is, an AMS and its position or an external holder,
//! so the printer card can name it and the slot can be added as a spool when no spool has it.
//! A slot with no tag shows the spool a person put in its place, `placed`.

use std::sync::Arc;

use axum::Router;
use axum::extract::Query;
use axum::extract::State;
use axum::response::IntoResponse;
use axum::response::Response;
use axum::routing::get;
use axum::{Extension, Json};
use prism3d_contracts::host::identity_v1::Caller;
use rust_decimal::Decimal;
use serde::Deserialize;
use serde_json::json;

use crate::AppState;
use crate::Failure;
use crate::details::Stored;
use crate::details::entry;
use crate::details::stored;
use crate::machines::SelectedSlot;

pub fn routes() -> Router<AppState> {
    Router::new().route("/api/filament/printer-slot", get(slot))
}

/// A slot as the printer service reports it. Every field is optional: a slot without a tag
/// matches no spool, and one without a brand, product or color no catalog color.
#[derive(Debug, Deserialize)]
struct Slot {
    /// The tag's kind, such as `bambu_rfid`.
    tag_kind: Option<String>,
    tag: Option<String>,
    brand: Option<String>,
    /// The printer's name for the product, such as "PLA Basic".
    product: Option<String>,
    /// `#RRGGBB`.
    color: Option<String>,
    /// The printer's id in the workshop.
    printer: Option<uuid::Uuid>,
    /// The printer's id for the slot's AMS unit, for a slot in an AMS.
    unit_id: Option<i32>,
    /// The slot's number in its AMS unit, from 1.
    slot: Option<i32>,
    /// The external holder, keyed as the printer service keys it, for an external spool.
    holder: Option<String>,
}

/// The place a slot is, and its position in it, if an AMS.
struct SlotPlace {
    id: uuid::Uuid,
    code: String,
    name: String,
    position: Option<i32>,
}

impl SlotPlace {
    fn json(&self) -> serde_json::Value {
        json!({ "code": self.code, "name": self.name, "position": self.position })
    }
}

/// The place a slot is: the AMS it is in, with its position, or the external holder it is on.
/// A slot that names neither is on its printer's "External" holder.
async fn slot_place(
    pool: &sqlx::PgPool,
    slot: &SelectedSlot,
) -> Result<Option<SlotPlace>, sqlx::Error> {
    let holder: Option<(uuid::Uuid, String, String)> =
        sqlx::query_as("select id, code, name from places where id = $1")
            .bind(slot.place_id)
            .fetch_optional(pool)
            .await?;
    Ok(holder.map(|(id, code, name)| SlotPlace {
        id,
        code,
        name,
        position: slot.inventory_position(),
    }))
}

#[derive(Default, sqlx::FromRow)]
struct Report {
    tag_kind: Option<String>,
    tag: Option<String>,
    brand: Option<String>,
    product: Option<String>,
    color: Option<String>,
}

async fn report(pool: &sqlx::PgPool, slot: &SelectedSlot) -> Result<Report, sqlx::Error> {
    sqlx::query_as(
        "select tag_kind, tag, brand, product, color from filament_slot_display
         where place_id = $1 and position = coalesce($2, 1) and loaded",
    )
    .bind(slot.place_id)
    .bind(slot.inventory_position())
    .fetch_optional(pool)
    .await
    .map(Option::unwrap_or_default)
}

/// The spool a person put in the slot's place, for a slot whose tag names none: the one placed
/// there most recently.
async fn placed(pool: &sqlx::PgPool, place: &SlotPlace) -> Result<Option<Tagged>, sqlx::Error> {
    sqlx::query_as::<_, Tagged>(concat!(
        "select s.code, ",
        stored!(),
        " as details, s.remaining_weight_grams from spools s where s.place_id = $1 \
         and s.position is not distinct from $2 and s.archived_at is null \
         order by s.placed_at desc nulls last, s.number limit 1",
    ))
    .bind(place.id)
    .bind(place.position)
    .fetch_optional(pool)
    .await
}

/// A spool as the printer card names it.
fn named(spool: Tagged) -> serde_json::Value {
    let entry = entry(&spool.details);
    json!({
        "code": spool.code,
        "color_name": entry.as_ref().map(|entry| entry.color.name.clone()),
        "material": entry.as_ref().map(|entry| entry.filament.material.clone()),
        "hex": entry.as_ref().and_then(|entry| entry.color.hex.clone()),
        "remaining_weight_grams": spool.remaining_weight_grams,
    })
}

#[derive(sqlx::FromRow)]
struct Tagged {
    code: String,
    details: sqlx::types::Json<Stored>,
    remaining_weight_grams: Decimal,
}

/// The spool with the slot's tag, the catalog color it matches, and the place the slot is, each
/// `null` when there is none.
async fn slot(
    State(state): State<AppState>,
    Query(slot): Query<Slot>,
    axum::Extension(access): axum::Extension<crate::access::Inventory>,
    caller: Option<Extension<Arc<Caller>>>,
) -> Result<Response, Failure> {
    let (selected, report) = select(&state, slot, access.can_edit).await?;
    let review = match (access.can_edit, &state.machines, &caller, &selected) {
        (true, Some(machines), Some(caller), Some(selected)) => machines
            .screen_reviews(&state.pool, &caller.0, std::slice::from_ref(selected))
            .await
            .pop()
            .flatten(),
        _ => None,
    };
    let spool = tagged(&state.pool, &report).await?.map(named);
    let matched = match (&report.brand, &report.product, &report.color) {
        (Some(brand), Some(product), Some(hex)) => state.catalog.slot_color(brand, product, hex)?,
        _ => None,
    };
    let color = matched
        .map(|entry| json!({ "filament_id": entry.filament.id, "color_id": entry.color.id }));
    let place = match &selected {
        Some(selected) => slot_place(&state.pool, selected).await?,
        None => None,
    };
    let placed = match (&spool, &place) {
        (None, Some(place)) => placed(&state.pool, place).await?.map(named),
        _ => None,
    };
    Ok(Json(json!({
        "spool": spool,
        "placed": placed,
        "color": color,
        "place": place.map(|place| place.json()),
        "placement_review": review,
    }))
    .into_response())
}

async fn select(
    state: &AppState,
    slot: Slot,
    editor: bool,
) -> Result<(Option<SelectedSlot>, Report), Failure> {
    let Some(printer) = slot.printer else {
        return Ok((
            None,
            Report {
                tag_kind: slot.tag_kind,
                tag: slot.tag,
                brand: slot.brand,
                product: slot.product,
                color: slot.color,
            },
        ));
    };
    if editor {
        state.reconcile_moves().await?;
    }
    let selected = SelectedSlot::by_slot(
        &state.pool,
        printer,
        slot.unit_id,
        slot.slot,
        slot.holder.as_deref(),
    )
    .await?;
    let facts = match &selected {
        Some(selected) => report(&state.pool, selected).await?,
        None => Report::default(),
    };
    Ok((selected, facts))
}

async fn tagged(pool: &sqlx::PgPool, report: &Report) -> Result<Option<Tagged>, sqlx::Error> {
    match (report.tag_kind.as_deref(), report.tag.as_deref()) {
        (Some(kind), Some(tag)) if !tag.trim().is_empty() => {
            sqlx::query_as::<_, Tagged>(concat!(
                "select s.code, ",
                stored!(),
                " as details, s.remaining_weight_grams from spool_tags t \
                 join spools s on s.id = t.spool_id \
                 where t.kind = $1 and t.value = $2 and t.released_at is null \
                   and s.archived_at is null and s.removed_at is null and not s.on_order",
            ))
            .bind(kind)
            .bind(tag.trim().to_ascii_uppercase())
            .fetch_optional(pool)
            .await
        }
        _ => Ok(None),
    }
}
