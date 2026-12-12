//! What the filament service knows about a spool a printer reports in a slot (#12; Figma
//! 222:1219 and 223:3426): the spool that has the slot's RFID tag, and the catalog color the
//! printer's description matches, and the printer's place, so the slot can be added as a spool
//! when no spool has it.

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
use crate::my_spools::entry_of;
use crate::places::sync_printers;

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
}

#[derive(sqlx::FromRow)]
struct Tagged {
    number: i64,
    catalog_id: Option<uuid::Uuid>,
    remaining_weight_grams: Decimal,
}

/// The spool with the slot's tag, the catalog color it matches, and the printer's place, each
/// `null` when there is none.
async fn slot(
    State(state): State<AppState>,
    Query(slot): Query<Slot>,
) -> Result<Response, Failure> {
    let tagged = match (slot.tag_kind.as_deref(), slot.tag.as_deref()) {
        (Some(kind), Some(tag)) if !tag.trim().is_empty() => {
            sqlx::query_as::<_, Tagged>(
                "select s.number, s.catalog_id, s.remaining_weight_grams from spool_tags t \
                 join spools s on s.id = t.spool_id \
                 where t.kind = $1 and t.value = $2 and t.released_at is null",
            )
            .bind(kind)
            .bind(tag.trim().to_ascii_uppercase())
            .fetch_optional(&state.pool)
            .await?
        }
        _ => None,
    };
    let spool = match tagged {
        Some(spool) => {
            let id = spool.catalog_id.map(|id| id.to_string());
            let color = entry_of(&state.catalog, id.as_deref())?.map(|entry| entry.color.name);
            Some(json!({
                "number": spool.number,
                "color_name": color,
                "remaining_weight_grams": spool.remaining_weight_grams,
            }))
        }
        None => None,
    };
    let matched = match (&slot.brand, &slot.product, &slot.color) {
        (Some(brand), Some(product), Some(hex)) => state.catalog.slot_color(brand, product, hex)?,
        _ => None,
    };
    let color = matched
        .map(|entry| json!({ "filament_id": entry.filament.id, "color_id": entry.color.id }));
    let place = match slot.printer {
        Some(printer) => {
            sync_printers(&state.pool).await?;
            sqlx::query_as::<_, (uuid::Uuid, String)>(
                "select p.id, coalesce(pr.name, p.name) from places p \
                 left join printers pr on pr.id = p.printer_id where p.printer_id = $1",
            )
            .bind(printer)
            .fetch_optional(&state.pool)
            .await?
        }
        None => None,
    };
    let place = place.map(|(id, name)| json!({ "id": id, "name": name }));
    Ok(Json(json!({ "spool": spool, "color": color, "place": place })).into_response())
}
