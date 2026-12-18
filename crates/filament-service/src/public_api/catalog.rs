//! The published catalog through the public API (ADR 0021): its filaments and colors, and how many
//! spools of each you have in stock. Needs `catalog:read`. The same catalog reads as the app's
//! catalog routes; only the shape and the units differ.

use std::collections::HashMap;

use axum::Json;
use axum::extract::Path;
use axum::extract::Query;
use axum::extract::State;
use filament::catalog::Color;
use filament::catalog::Family;
use filament::catalog::Filament;
use filament::catalog::Owned;
use filament::catalog::Range;
use serde_json::Value;
use serde_json::json;

use super::Params;
use super::caller::Caller;
use super::page::Page;
use super::problem::Problem;
use super::units::Units;
use crate::AppState;
use crate::catalog::owned;

const SCOPE: &str = "catalog:read";

fn hexes(color: &Color) -> Vec<String> {
    hex_list(&color.hexes, color.hex.as_ref())
}

/// A color's hexes as `#RRGGBB`, once each: each of a multicolor filament's `hexes`, or its one
/// `hex`. A hex with alpha keeps its color, and one that is not a color is left out. A spool's
/// copy of a color and the catalog's color answer the same way.
pub(crate) fn hex_list(hexes: &[String], hex: Option<&String>) -> Vec<String> {
    let given: Vec<&String> = if hexes.is_empty() {
        hex.into_iter().collect()
    } else {
        hexes.iter().collect()
    };
    let mut seen = std::collections::BTreeSet::new();
    given
        .into_iter()
        .filter_map(|hex| rgb(hex))
        .filter(|hex| seen.insert(hex.clone()))
        .collect()
}

fn rgb(hex: &str) -> Option<String> {
    let digits = hex.trim().trim_start_matches('#').get(..6)?;
    digits
        .chars()
        .all(|digit| digit.is_ascii_hexdigit())
        .then(|| format!("#{}", digits.to_ascii_uppercase()))
}

fn owned_of(color: &Color, owned: &Owned) -> usize {
    owned.get(&color.id).copied().unwrap_or(0)
}

pub(super) fn range(range: Option<Range>, units: Units) -> Value {
    let end = |value: Option<f64>| value.map(|celsius| units.temperature(celsius));
    let range = range.unwrap_or(Range {
        min: None,
        max: None,
    });
    json!({ "min": end(range.min), "max": end(range.max) })
}

/// A filament as the contract's `CatalogFilament` gives it.
fn filament_answer(filament: &Filament, owned: &Owned, units: Units) -> Value {
    let colors: Vec<Value> = filament
        .colors
        .iter()
        .map(|color| {
            json!({
                "id": color.id,
                "name": color.name,
                "hex": hexes(color),
                "owned": owned_of(color, owned),
            })
        })
        .collect();
    let in_stock: usize = filament
        .colors
        .iter()
        .map(|color| owned_of(color, owned))
        .sum();
    let drying = filament.drying.map(|drying| {
        json!({
            "temperature": drying.temperature.map(|celsius| units.temperature(celsius)),
            "duration": drying.hours.map(|hours| units.duration(hours * 60.0)),
        })
    });
    json!({
        "id": filament.id,
        "brand": filament.brand.name,
        "name": filament.name,
        "material": filament.material,
        "diameters": filament.diameters.iter().map(|mm| units.length(*mm)).collect::<Vec<_>>(),
        "density": filament.density.map(|density| units.density(density)),
        "nozzle_temperature": range(filament.nozzle, units),
        "bed_temperature": range(filament.bed, units),
        "drying": drying,
        "discontinued": filament.discontinued,
        "colors": colors,
        "owned": in_stock,
    })
}

/// The search the query asks for, or each thing wrong with it.
fn search_query(params: &Params) -> Result<(filament::catalog::Query, Page, Units), Problem> {
    let mut errors = Vec::new();
    let units = params.units(&mut errors);
    let page = params.page(&mut errors);
    let color = params.get("color_family").and_then(|family| {
        let parsed = serde_json::from_value::<Family>(json!(family)).ok();
        if parsed.is_none() {
            errors.push(super::problem::FieldError::parameter(
                "color_family",
                format!("{family} is not a color family."),
            ));
        }
        parsed
    });
    let owned = params.flag("owned", &mut errors);
    if !errors.is_empty() {
        return Err(Problem::invalid(errors));
    }
    let query = filament::catalog::Query {
        q: params.get("q").map(str::to_string),
        material: params.get("material").map(str::to_string),
        brand: params.get("brand").map(str::to_string),
        color,
        owned,
        offset: Some(page.offset),
        limit: Some(page.limit),
        ..Default::default()
    };
    Ok((query, page, units))
}

pub async fn search(
    caller: Caller,
    State(state): State<AppState>,
    Query(params): Query<HashMap<String, String>>,
) -> Result<Json<Value>, Problem> {
    caller.needs(SCOPE)?;
    let params = Params(params);
    let (query, page, units) = search_query(&params)?;
    let owned = owned(&state.pool).await?;
    let found = state.catalog.search(&query, &owned)?;
    let mut items = Vec::with_capacity(found.filaments.len());
    for card in &found.filaments {
        if let Some(filament) = state.catalog.filament(&card.id)? {
            items.push(filament_answer(&filament, &owned, units));
        }
    }
    let next = page.next(found.filaments.len(), found.total);
    Ok(Json(json!({ "items": items, "next": next })))
}

pub async fn filament(
    caller: Caller,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(params): Query<HashMap<String, String>>,
) -> Result<Json<Value>, Problem> {
    caller.needs(SCOPE)?;
    let units = Params(params).only_units()?;
    let filament = state
        .catalog
        .filament(&id)?
        .ok_or_else(|| Problem::not_found(format!("The catalog has no filament {id}.")))?;
    let owned = owned(&state.pool).await?;
    Ok(Json(filament_answer(&filament, &owned, units)))
}

pub async fn color(
    caller: Caller,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(params): Query<HashMap<String, String>>,
) -> Result<Json<Value>, Problem> {
    caller.needs(SCOPE)?;
    let units = Params(params).only_units()?;
    let (filament, color) = state
        .catalog
        .color(&id)?
        .ok_or_else(|| Problem::not_found(format!("The catalog has no color {id}.")))?;
    let owned = owned(&state.pool).await?;
    Ok(Json(json!({
        "id": color.id,
        "name": color.name,
        "hex": hexes(&color),
        "transmission_distance": color.transmission_distance.map(|mm| units.length(mm)),
        "filament": {
            "id": filament.id,
            "brand": filament.brand.name,
            "name": filament.name,
            "material": filament.material,
        },
        "owned": owned_of(&color, &owned),
    })))
}

#[cfg(test)]
mod tests {
    use super::hex_list;
    use super::rgb;

    #[test]
    fn a_multicolor_filament_answers_each_hex_once_and_a_plain_one_its_one() {
        let hexes = ["#5fb8a6", "#C9E7E1", "#5FB8A6", "nope"].map(str::to_string);
        assert_eq!(hex_list(&hexes, None), ["#5FB8A6", "#C9E7E1"]);
        let one = "#2b2b2e".to_string();
        assert_eq!(hex_list(&[], Some(&one)), ["#2B2B2E"]);
        assert!(hex_list(&[], None).is_empty());
    }

    #[test]
    fn a_hex_is_answered_as_six_upper_case_digits_or_not_at_all() {
        assert_eq!(rgb("#c12e1f").as_deref(), Some("#C12E1F"));
        assert_eq!(rgb("C12E1F").as_deref(), Some("#C12E1F"));
        assert_eq!(rgb("#C12E1F80").as_deref(), Some("#C12E1F"));
        assert_eq!(rgb("#C12"), None);
        assert_eq!(rgb("#red123"), None);
    }
}
