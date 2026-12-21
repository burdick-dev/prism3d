//! What the filament service knows about a spool a printer reports in a slot (#12; Figma
//! 222:1219 and 223:3426): the spool that has the slot's RFID tag, the catalog color the printer's
//! description matches, and the place the slot is, an AMS and its position or an external holder,
//! so the printer card can name it and the slot can be added as a spool when no spool has it.
//! A slot with no tag shows the spool a person put in its place, `placed`.

use axum::Json;
use axum::Router;
use axum::extract::Query;
use axum::extract::State;
use axum::response::IntoResponse;
use axum::response::Response;
use axum::routing::get;
use rust_decimal::Decimal;
use serde::Deserialize;
use serde_json::json;

use crate::AppState;
use crate::Failure;
use crate::details::Stored;
use crate::details::entry;
use crate::details::stored;
use crate::printer_places;
use crate::printer_places::attached;
use crate::printer_places::current_holder;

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
    printer: uuid::Uuid,
    slot: &Slot,
) -> Result<Option<SlotPlace>, sqlx::Error> {
    if let Some(unit) = slot.unit_id {
        // An AMS that was unplugged keeps its printer and unit id, so the one attached wins.
        let ams: Option<(uuid::Uuid, String, String)> = sqlx::query_as(concat!(
            "select p.id, p.code, p.name from places p where p.kind = 'ams' and p.printer_id = $1 \
             and p.unit_id = $2 order by ",
            attached!(),
            " desc limit 1",
        ))
        .bind(printer)
        .bind(unit)
        .fetch_optional(pool)
        .await?;
        return Ok(ams.map(|(id, code, name)| SlotPlace {
            id,
            code,
            name,
            position: slot.slot,
        }));
    }
    let holder: Option<(uuid::Uuid, String, String)> = sqlx::query_as(concat!(
        "select p.id, p.code, place_name(p.name, p.label, pr.name) from places p \
         join printers pr on pr.id = p.printer_id \
         where p.printer_id = $1 and p.holder = coalesce($2, 'external') and ",
        current_holder!(),
    ))
    .bind(printer)
    .bind(&slot.holder)
    .fetch_optional(pool)
    .await?;
    Ok(holder.map(|(id, code, name)| SlotPlace {
        id,
        code,
        name,
        position: None,
    }))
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
) -> Result<Response, Failure> {
    if access.can_edit && slot.printer.is_some() {
        printer_places::sync(&state.pool).await?;
    }
    let tagged = match (slot.tag_kind.as_deref(), slot.tag.as_deref()) {
        (Some(kind), Some(tag)) if !tag.trim().is_empty() => {
            sqlx::query_as::<_, Tagged>(concat!(
                "select s.code, ",
                stored!(),
                " as details, s.remaining_weight_grams from spool_tags t \
                 join spools s on s.id = t.spool_id \
                 where t.kind = $1 and t.value = $2 and t.released_at is null",
            ))
            .bind(kind)
            .bind(tag.trim().to_ascii_uppercase())
            .fetch_optional(&state.pool)
            .await?
        }
        _ => None,
    };
    let spool = tagged.map(named);
    let matched = match (&slot.brand, &slot.product, &slot.color) {
        (Some(brand), Some(product), Some(hex)) => state.catalog.slot_color(brand, product, hex)?,
        _ => None,
    };
    let color = matched
        .map(|entry| json!({ "filament_id": entry.filament.id, "color_id": entry.color.id }));
    let place = match slot.printer {
        Some(printer) => slot_place(&state.pool, printer, &slot).await?,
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
    }))
    .into_response())
}
