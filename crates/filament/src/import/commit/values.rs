//! The file's values of a spool's filament and color, by the keys a spool's edits use. A linked
//! spool keeps those that differ from the catalog's as its own; a custom spool's copy is made of
//! them. A temperature the file gives is one value, kept as a range from it to itself, and the
//! same as the catalog's when the catalog's range holds it. Flow ratio and pressure advance have
//! no field on a spool, so they go into its notes.

use rust_decimal::Decimal;
use rust_decimal::prelude::ToPrimitive;
use serde_json::Value;
use serde_json::json;

use crate::details::Details;
use crate::details::Edits;
use crate::import::ImportedSpool;

type Read = fn(&ImportedSpool) -> Option<Decimal>;

const NUMBERS: [(&str, Read); 3] = [
    ("color.transmission_distance", |spool| spool.td),
    ("size.diameter", |spool| spool.diameter_mm),
    ("filament.density", |spool| spool.density),
];

const TEMPERATURES: [(&str, Read); 2] = [
    ("filament.nozzle", |spool| spool.nozzle_temp),
    ("filament.bed", |spool| spool.bed_temp),
];

/// What a custom spool needs, by key: the file's value, then the other values it may take, in
/// the order they are tried, else the words a blank one takes.
const NAMES: [(&str, Read2, &str); 4] = [
    (
        "brand",
        |spool| [spool.brand.clone(), None],
        "Unknown brand",
    ),
    (
        "filament.name",
        |spool| [spool.product.clone(), spool.material.clone()],
        "Unknown filament",
    ),
    (
        "filament.material",
        |spool| [spool.material.clone(), spool.product.clone()],
        "Unknown material",
    ),
    (
        "color.name",
        |spool| [spool.color_name.clone(), spool.hexes.first().cloned()],
        "Unnamed color",
    ),
];

type Read2 = fn(&ImportedSpool) -> [Option<String>; 2];

/// Every value of the filament and color the file gives for `spool`.
pub(super) fn of_file(spool: &ImportedSpool) -> Edits {
    let numbers = NUMBERS
        .iter()
        .filter_map(|(key, read)| Some((key.to_string(), json!(read(spool)?.to_f64()?))));
    let temperatures = TEMPERATURES.iter().filter_map(|(key, read)| {
        let degrees = read(spool)?.to_f64()?;
        Some((key.to_string(), json!({ "min": degrees, "max": degrees })))
    });
    let material = spool
        .material
        .iter()
        .map(|material| ("filament.material".to_string(), json!(material)));
    hexes(spool)
        .into_iter()
        .chain(material)
        .chain(numbers)
        .chain(temperatures)
        .collect()
}

/// The file's first hex as the color's hex, and its hexes when it gives several, else none.
fn hexes(spool: &ImportedSpool) -> Vec<(String, Value)> {
    let first = spool
        .hexes
        .first()
        .map(|hex| ("color.hex".to_string(), json!(hex)));
    // One hex also clears a multi-color catalog color's hexes, so the spool shows the file's.
    let all = (!spool.hexes.is_empty()).then(|| {
        let many = spool.hexes.len() > 1;
        let hexes = spool.hexes.iter().filter(|_| many).collect::<Vec<_>>();
        ("color.hexes".to_string(), json!(hexes))
    });
    first.into_iter().chain(all).collect()
}

/// The values in `values` that differ from `copy`'s.
pub(super) fn own(copy: &Details, values: Edits) -> Edits {
    let copied = serde_json::to_value(copy).unwrap_or(Value::Null);
    values
        .into_iter()
        .filter(|(key, value)| differs(copied.pointer(&pointer(key)), value))
        .collect()
}

/// The values a custom spool's copy takes over `base`: the file's that differ from it, and its
/// color's name; and, without a catalog filament to start from, its brand, product and material.
pub(super) fn custom(base: &Details, spool: &ImportedSpool, from_filament: bool) -> Edits {
    let mut values = own(base, of_file(spool));
    let names = NAMES
        .iter()
        .filter(|(key, _, _)| !from_filament || *key == "color.name")
        .map(|(key, read, blank)| (key.to_string(), json!(named(read(spool), blank))));
    values.extend(names);
    values
}

fn named(tried: [Option<String>; 2], blank: &str) -> String {
    tried
        .into_iter()
        .flatten()
        .next()
        .unwrap_or_else(|| blank.to_string())
}

fn pointer(key: &str) -> String {
    format!("/{}", key.replace('.', "/"))
}

/// Whether the file's `value` differs from the copied one: a temperature when the copied range
/// does not hold it, anything else when it is not the same.
fn differs(copied: Option<&Value>, value: &Value) -> bool {
    match (copied, degrees(value)) {
        (Some(range), Some(degrees)) => !holds(range, degrees),
        _ => copied != Some(value),
    }
}

/// The temperature a range from one value to itself is.
fn degrees(value: &Value) -> Option<f64> {
    let min = value.get("min")?.as_f64()?;
    (value.get("max")?.as_f64()? == min).then_some(min)
}

fn holds(range: &Value, degrees: f64) -> bool {
    let end = |name: &str| range.get(name).and_then(Value::as_f64);
    match (end("min"), end("max")) {
        (None, None) => false,
        (min, max) => min.is_none_or(|min| min <= degrees) && max.is_none_or(|max| degrees <= max),
    }
}
