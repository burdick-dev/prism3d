//! Spools through the public API (ADR 0021): a page of them, filtered, or one by its code, as the
//! contract's `Spool`. Needs `spools:read`. A spool's filament is what the app shows on its page:
//! its copy of the catalog, with the values a person edited in place of the copied ones.

use std::collections::BTreeSet;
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
use super::catalog::range;
use super::catalog::rgb;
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
    let color = &details.color;
    let hexes = if color.hexes.is_empty() {
        color.hex.iter().collect::<Vec<_>>()
    } else {
        color.hexes.iter().collect()
    };
    let mut seen = BTreeSet::new();
    hexes
        .into_iter()
        .filter_map(|hex| rgb(hex))
        .filter(|hex| seen.insert(hex.clone()))
        .collect()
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
        "state": if row.archived_at.is_some() { "used_up" } else { "in_stock" },
        "removed_at": null,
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

/// Brings what printers reported into the spools before they are read, as the app's pages do.
async fn caught_up(state: &AppState) -> Result<(), Problem> {
    printer_moves::apply(&state.pool).await?;
    print_usage::apply(&state.pool).await?;
    ams_drying::apply(&state.pool).await?;
    Ok(())
}

/// The filter the query asks for, with the material and page, or each thing wrong with them.
fn filter_of(
    params: &Params,
) -> Result<(Filter<'_>, Option<&str>, super::page::Page, Units), Problem> {
    let mut errors = Vec::new();
    let units = params.units(&mut errors);
    let page = params.page(&mut errors);
    let state = params.get("state");
    if let Some(state) = state.filter(|state| !["in_stock", "used_up"].contains(state)) {
        errors.push(FieldError::parameter(
            "state",
            format!("{state} is not a state. Send in_stock or used_up."),
        ));
    }
    // No spool is removed yet, so asking for removed ones changes nothing; it is still checked.
    params.flag("removed", &mut errors);
    let tag = params.get("tag").map(tag_key);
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
        place: params.get("place").map(crate::places::normal),
        color_id: params.get("color_id"),
        tag,
    };
    Ok((filter, params.get("material"), page, units))
}

pub async fn list(
    caller: Caller,
    State(state): State<AppState>,
    Query(params): Query<HashMap<String, String>>,
) -> Result<Json<Value>, Problem> {
    caller.needs(SCOPE)?;
    let params = Params(params);
    let (filter, material, page, units) = filter_of(&params)?;
    caught_up(&state).await?;
    let codes = spool_reads::codes(&state.pool, &filter).await?;
    let (shown, total) = match material {
        // Material is compared on the values shown, so every spool the rest keeps is read.
        Some(material) => {
            let kept: Vec<Read> = spool_reads::read(&state.pool, &codes)
                .await?
                .into_iter()
                .filter(|read| same_material(read, material))
                .collect();
            let total = kept.len();
            let shown: Vec<Read> = kept
                .into_iter()
                .skip(page.offset)
                .take(page.limit)
                .collect();
            (shown, total)
        }
        None => {
            let wanted: Vec<String> = codes
                .iter()
                .skip(page.offset)
                .take(page.limit)
                .cloned()
                .collect();
            (spool_reads::read(&state.pool, &wanted).await?, codes.len())
        }
    };
    let items: Vec<Value> = shown.iter().map(|read| answer(read, units)).collect();
    let next = page.next(items.len(), total);
    Ok(Json(json!({ "items": items, "next": next })))
}

fn same_material(read: &Read, material: &str) -> bool {
    read.row.details.0.shown().is_some_and(|details| {
        details
            .filament
            .material
            .trim()
            .eq_ignore_ascii_case(material.trim())
    })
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
    let read = spool_reads::read(&state.pool, &[code.to_string()])
        .await?
        .pop()
        .ok_or_else(|| Problem::not_found(format!("No spool has the code {code}.")))?;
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
