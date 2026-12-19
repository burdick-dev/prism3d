//! Spools through the public API (ADR 0021): a page of them, filtered, or one by its code, as the
//! contract's `Spool`. Needs `spools:read`. A spool's filament is what the app shows on its page:
//! its copy of the catalog, with the values a person edited in place of the copied ones.

use std::collections::HashMap;

use axum::Json;
use axum::extract::Path;
use axum::extract::Query;
use axum::extract::State;
use axum::response::Response;
use filament::details::Details;
use filament::details::Edits;
use filament::import::plan::tag_key;
use filament::spool_code::SpoolCode;
use serde_json::Value;
use serde_json::json;

use super::Params;
use super::caller::Caller;
use super::catalog::hex_list;
use super::catalog::range;
use super::problem::FieldError;
use super::problem::Problem;
use super::spool_reads;
use super::spool_reads::Filter;
use super::spool_reads::Read;
use super::tagged;
use super::units::Units;
use crate::AppState;
use crate::ams_drying;
use crate::print_usage;
use crate::printer_moves;

const SCOPE: &str = "spools:read";

/// The filament values the contract names, each with the edit keys that change it.
const EDITABLE: [(&str, &[&str]); 8] = [
    ("brand", &["brand"]),
    ("name", &["filament.name"]),
    ("material", &["filament.material"]),
    ("color", &["color.name", "color.hex", "color.hexes"]),
    ("diameter", &["size.diameter"]),
    ("density", &["filament.density"]),
    ("nozzle_temperature", &["filament.nozzle"]),
    ("bed_temperature", &["filament.bed"]),
];

/// The filament values a person changed over the catalog's, by the contract's names.
fn edited(edits: &Edits) -> Vec<&'static str> {
    EDITABLE
        .iter()
        .filter(|(_, keys)| keys.iter().any(|key| edits.contains_key(*key)))
        .map(|(name, _)| *name)
        .collect()
}

fn hexes(details: &Details) -> Vec<String> {
    hex_list(&details.color.hexes, details.color.hex.as_ref())
}

fn filament(read: &Read, units: Units) -> Value {
    let shown = read.row.details.0.shown();
    let Some(details) = shown else {
        return json!({
            "color_id": read.row.color_id,
            "brand": null,
            "name": "",
            "material": null,
            "color": { "name": null, "hex": [] },
            "diameter": null,
            "density": null,
            "nozzle_temperature": range(None, units),
            "bed_temperature": range(None, units),
            "edited": edited(&read.row.details.0.edited),
        });
    };
    let text = |value: &str| (!value.trim().is_empty()).then(|| value.to_string());
    let diameter = details
        .size
        .diameter
        .or_else(|| details.filament.diameters.first().copied());
    json!({
        "color_id": read.row.color_id,
        "brand": text(&details.brand),
        "name": details.filament.name,
        "material": text(&details.filament.material),
        "color": { "name": text(&details.color.name), "hex": hexes(&details) },
        "diameter": diameter.map(|mm| units.length(mm)),
        "density": details.filament.density.map(|density| units.density(density)),
        "nozzle_temperature": range(details.filament.nozzle, units),
        "bed_temperature": range(details.filament.bed, units),
        "edited": edited(&read.row.details.0.edited),
    })
}

fn place_ref(code: &Option<String>, name: &Option<String>, spot: Value) -> Value {
    match (code, name) {
        (Some(code), Some(name)) => json!({ "code": code, "name": name, "spot": spot }),
        _ => Value::Null,
    }
}

fn spot(column: Option<i32>, row: Option<i32>, position: Option<i32>) -> Value {
    json!({ "column": column, "row": row, "position": position })
}

/// A spool as the contract's `Spool` gives it.
fn answer(read: &Read, units: Units) -> Value {
    let row = &read.row;
    let price = match (&row.price, &row.currency) {
        (Some(amount), Some(currency)) => json!({ "amount": amount, "currency": currency }),
        _ => Value::Null,
    };
    let tags: Vec<Value> = read
        .tags
        .iter()
        .map(|tag| json!({ "id": tag.id, "kind": tag.kind, "value": tag.value, "added_at": tag.added_at }))
        .collect();
    let last_drying = read.drying.as_ref().map(|run| {
        json!({
            "id": run.id,
            "started_at": run.started_at,
            "duration": run.duration_seconds.map(|seconds| units.duration(seconds as f64 / 60.0)),
            "temperature": run.temperature_celsius.map(|celsius| units.temperature(f64::from(celsius))),
            "place": place_ref(&run.place_code, &run.place_name, spot(None, None, None)),
        })
    });
    json!({
        "code": row.code,
        "state": state(row),
        "removed_at": row.removed_at,
        "filament": filament(read, units),
        "amount": {
            "starting": units.weight(row.starting_grams),
            "remaining": units.weight(row.remaining_grams),
            "empty_spool": row.empty_grams.map(|grams| units.weight(grams)),
        },
        "place": place_ref(&row.place_code, &row.place_name, spot(row.spot_column, row.spot_row, row.position)),
        "home": place_ref(&row.home_code, &row.home_name, spot(row.home_column, row.home_row, None)),
        "purchase": {
            "price": price,
            "seller": row.seller,
            "order_number": row.order_number,
            "purchase_date": row.bought_on,
            "lot": row.lot,
            "purchased_as": row.bought_as,
        },
        "tags": tags,
        "last_drying": last_drying,
        "notes": row.notes,
        "created_at": row.created_at,
        "updated_at": row.updated_at,
    })
}

/// The spool's state as the API names it.
fn state(row: &spool_reads::Row) -> &'static str {
    match (row.on_order, row.archived_at) {
        (true, _) => "on_order",
        (false, Some(_)) => "used_up",
        (false, None) => "in_stock",
    }
}

/// Brings what printers reported into the spools before they are read, as the app's pages do.
async fn caught_up(state: &AppState) -> Result<(), Problem> {
    printer_moves::apply(&state.pool).await?;
    print_usage::apply(&state.pool).await?;
    ams_drying::apply(&state.pool).await?;
    Ok(())
}

/// The states a spool can be in.
const STATES: [&str; 3] = ["in_stock", "on_order", "used_up"];

/// A query parameter's value, or `None` when it is left out or blank, so `?material=` keeps
/// every spool as leaving it out does.
fn given<'a>(params: &'a Params, name: &str) -> Option<&'a str> {
    params.get(name).filter(|value| !value.trim().is_empty())
}

/// The filter and page the query asks for, or each thing wrong with them.
fn filter_of(params: &Params) -> Result<(Filter<'_>, super::page::Page, Units), Problem> {
    let mut errors = Vec::new();
    let units = params.units(&mut errors);
    let page = params.page(&mut errors);
    let state = given(params, "state");
    if let Some(state) = state.filter(|state| !STATES.contains(state)) {
        errors.push(FieldError::parameter(
            "state",
            format!("{state} is not a state. Send in_stock, on_order or used_up."),
        ));
    }
    let removed = params.flag("removed", &mut errors);
    let tag = given(params, "tag").map(tag_key);
    if tag.as_deref() == Some("") {
        errors.push(FieldError::parameter(
            "tag",
            "Send the tag's letters and digits.",
        ));
    }
    if !errors.is_empty() {
        return Err(Problem::invalid(errors));
    }
    let filter = Filter {
        state,
        place: given(params, "place").map(crate::places::normal),
        color_id: given(params, "color_id"),
        material: given(params, "material"),
        tag,
        removed,
    };
    Ok((filter, page, units))
}

pub async fn list(
    caller: Caller,
    State(state): State<AppState>,
    Query(params): Query<HashMap<String, String>>,
) -> Result<Json<Value>, Problem> {
    caller.needs(SCOPE)?;
    let params = Params(params);
    let (filter, page, units) = filter_of(&params)?;
    caught_up(&state).await?;
    let codes = spool_reads::codes(&state.pool, &filter).await?;
    let wanted: Vec<String> = codes
        .iter()
        .skip(page.offset)
        .take(page.limit)
        .cloned()
        .collect();
    let shown = spool_reads::read(&state.pool, &wanted).await?;
    let items: Vec<Value> = shown.iter().map(|read| answer(read, units)).collect();
    let next = page.next(items.len(), codes.len());
    Ok(Json(json!({ "items": items, "next": next })))
}

pub async fn one(
    caller: Caller,
    State(state): State<AppState>,
    Path(code): Path<SpoolCode>,
    Query(params): Query<HashMap<String, String>>,
) -> Result<Response, Problem> {
    caller.needs(SCOPE)?;
    let units = Params(params).only_units()?;
    caught_up(&state).await?;
    answered(&state, &code, units).await
}

/// The spool `code` as it is read for the contract's `Spool`.
pub(super) async fn read_one(state: &AppState, code: &str) -> Result<Read, Problem> {
    spool_reads::read(&state.pool, &[code.to_string()])
        .await?
        .pop()
        .ok_or_else(|| Problem::not_found(format!("No spool has the code {code}.")))
}

/// The `ETag` of `read`, as its answer gives it.
pub(super) fn version(read: &Read) -> String {
    super::etag(&answer(read, Units::default()))
}

/// The spool `code` as the contract's `Spool`, in `units`, with its `ETag`: the answer to reading
/// it and to each change made to it.
pub(super) async fn answered(
    state: &AppState,
    code: &str,
    units: Units,
) -> Result<Response, Problem> {
    let read = read_one(state, code).await?;
    Ok(tagged(
        &answer(&read, Units::default()),
        answer(&read, units),
    ))
}

#[cfg(test)]
mod tests {
    use filament::details::Edits;
    use serde_json::json;

    use super::edited;

    #[test]
    fn an_edit_is_named_by_the_filament_value_it_changes_once_each_in_the_contracts_order() {
        let edits: Edits = [
            ("filament.bed", json!({ "min": 50 })),
            ("color.hexes", json!(["#112233"])),
            ("color.name", json!("Night")),
            ("brand", json!("Mine")),
            ("filament.drying", json!({ "temperature": 50 })),
        ]
        .into_iter()
        .map(|(key, value)| (key.to_string(), value))
        .collect();
        assert_eq!(edited(&edits), ["brand", "color", "bed_temperature"]);
        assert!(edited(&Edits::new()).is_empty());
    }
}
