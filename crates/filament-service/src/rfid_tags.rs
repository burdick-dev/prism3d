//! Linking a printer's RFID tag to a spool you already have (#123 step 7, #12; Figma 267:2640).
//! A spool added by hand has no RFID tag, because only a printer can read one, so a slot whose
//! tag no spool has can be linked to one of your spools without a tag instead of adding it again.
//!
//! Every link is checked against the live slot: the printer must report that tag in that slot
//! now (`printer_positions`, as the printer service writes it). This service only reads that
//! table.

use axum::Json;
use axum::Router;
use axum::extract::Path;
use axum::extract::State;
use axum::extract::rejection::JsonRejection;
use axum::response::IntoResponse;
use axum::response::Response;
use axum::routing::get;
use axum::routing::post;
use filament::catalog::Catalog;
use filament::catalog::Family;
use filament::place::Destination;
use filament::spool::Checked;
use filament::spool::CheckedTag;
use filament::spool::RfidTag;
use filament::spool_code::SpoolCode;
use serde::Serialize;
use serde_json::json;
use uuid::Uuid;

use crate::AppState;
use crate::Failure;
use crate::details::entry;
use crate::displace::Confirmed;
use crate::finishing;
use crate::history;
use crate::history::Change;
use crate::moving;
use crate::my_spools;
use crate::printer_moves;
use crate::printer_moves::report_place;
use crate::printer_places;
use crate::tag_links::link_tag;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/filament/spools/untagged", get(untagged))
        .route("/api/filament/spools/{code}/rfid-tag", post(link))
        .route("/api/filament/rfid-tags/unlinked", get(unlinked))
}

/// A new spool can take its place from its tag. An explicit destination must still agree.
pub async fn locate_new(change: &mut Change<'_>, spools: &mut Checked) -> Result<(), Failure> {
    let Some(tag) = &spools.rfid_tag else {
        return Ok(());
    };
    let slot = reported(change, tag).await?;
    let requested = spools.place.as_deref().map(crate::places::normal);
    if (requested.is_some() && requested != slot.place)
        || (spools.position.is_some() && spools.position != slot.position)
    {
        return Err(Failure::Conflict(
            "The RFID tag is in a different slot. Choose its current slot.".to_string(),
        ));
    }
    spools.place = slot.place;
    spools.position = slot.position;
    Ok(())
}

/// Resolve the physical place from the same report that authorizes the link. Keep the report
/// stable until the tag and placement commit together.
async fn reported(change: &mut Change<'_>, tag: &CheckedTag) -> Result<Destination, Failure> {
    let slot = &tag.slot;
    let place: Option<String> = sqlx::query_scalar(concat!(
        "select p.code from printer_positions pp ",
        report_place!(),
        " where pp.printer_id = $1 and pp.attached and pp.loaded \
         and pp.tag_kind = $2 and upper(btrim(pp.tag)) = $3 and case \
             when $4::integer is not null then pp.unit_id = $4 and pp.position = $5 \
             else pp.unit_id is null and pp.holder = coalesce($6, 'external') end \
         for share of pp, p",
    ))
    .bind(slot.printer)
    .bind(tag.kind.as_str())
    .bind(&tag.value)
    .bind(slot.unit_id)
    .bind(slot.slot)
    .bind(slot.holder.as_deref())
    .fetch_optional(&mut **change)
    .await?;
    if place.is_some() {
        return Ok(Destination {
            place,
            position: slot.unit_id.and(slot.slot),
            ..Destination::default()
        });
    }
    Err(Failure::Conflict(
        "The printer does not read that RFID tag in that slot now. Load the spool there and try \
         again."
            .to_string(),
    ))
}

/// Links the RFID tag a printer reads in a slot to the spool, which has none: from the slot's
/// "Which of your spools is this?" or the spool's Link from slot.
async fn link(
    State(state): State<AppState>,
    Path(code): Path<SpoolCode>,
    form: Result<Json<Confirmed<RfidTag>>, JsonRejection>,
) -> Result<Response, Failure> {
    let Json(Confirmed { form, expected }) = form?;
    let tag = form
        .checked()
        .ok_or_else(|| Failure::Refused("Choose the slot whose tag to link.".to_string()))?;
    printer_places::sync(&state.pool).await?;
    let mut change = state.pool.begin().await?;
    let destination = reported(&mut change, &tag).await?;
    if let Some(expected) = expected {
        expected.check(&mut change, &destination, &code).await?;
    }
    let spool = history::current(&mut change, &code).await?;
    spool.in_use()?;
    let tagged: bool = sqlx::query_scalar(
        "select exists (select 1 from spool_tags where spool_id = $1 and kind <> 'nfc' \
         and released_at is null)",
    )
    .bind(spool.id)
    .fetch_one(&mut *change)
    .await?;
    if tagged {
        return Err(Failure::Conflict(
            "This spool already has an RFID tag. Remove it first.".to_string(),
        ));
    }
    link_tag(&mut change, spool.id, tag.kind.as_str(), &tag.value).await?;
    let detail = json!({ "kind": tag.kind.as_str(), "value": tag.value });
    history::record(&mut change, spool.id, "tag_added", detail).await?;
    // This is a person's placement, not a replay of a possibly already consumed report.
    moving::place_it(&mut change, spool.id, &destination).await?;
    change.commit().await?;
    finishing::answer(&state, &code).await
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
    printer_moves::apply(&state.pool).await?;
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
}

/// The slots of attached AMS units and external holders that read an RFID tag no spool has, in
/// the order of Places.
async fn unlinked(State(state): State<AppState>) -> Result<Response, Failure> {
    printer_places::sync(&state.pool).await?;
    let rows: Vec<Row> = sqlx::query_as(concat!(
        "select pp.printer_id as printer, pp.unit_id, pp.position, pp.holder, pp.tag_kind as kind, \
         upper(btrim(pp.tag)) as value, place_name(p.name, p.label, pr.name) as place, \
         (select s.code from spools s where s.place_id = p.id and s.archived_at is null \
             and s.position is not distinct from (case when p.kind = 'ams' then pp.position end) \
             order by s.placed_at desc, s.number limit 1) as placed, \
         pp.material, pp.color, pp.brand, pp.product \
         from printer_positions pp join printers pr on pr.id = pp.printer_id ",
        report_place!(),
        " where pp.attached and pp.loaded and btrim(pp.tag) <> '' \
         and not exists (select 1 from spool_tags t where t.kind = pp.tag_kind \
             and t.value = upper(btrim(pp.tag)) and t.released_at is null) \
         order by p.position, lower(place_name(p.name, p.label, pr.name)), pp.position",
    ))
    .fetch_all(&state.pool)
    .await?;
    let mut slots = Vec::new();
    for row in rows {
        let in_ams = row.unit_id.is_some();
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
            position: in_ams.then_some(row.position),
            brand: row.brand,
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
