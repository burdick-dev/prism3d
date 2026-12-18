//! A spool's values as it shows them: its copy, with the values edited on the spool in place of
//! the copied ones. An edited value is the person's own ("yours") and stays when the catalog
//! changes.

use std::collections::BTreeMap;
use std::collections::BTreeSet;

use serde::Deserialize;
use serde_json::Value;

use super::Details;
use super::MeasurementDetails;
use crate::catalog::Made;

/// The values edited on a spool, by field key, such as `color.hex` or `filament.bed`. A data
/// sheet result is `datasheet.<property>.<direction>`, its direction `XY`, `Z` or `-`, and its
/// value the result's `value`, `unit`, `plus_minus` and `standard`, or null to leave it out.
pub type Edits = BTreeMap<String, Value>;

/// The fields a spool can edit, other than data sheet results. Each is the path to its value in
/// the copy, with `.` between the parts.
pub(super) const FIELDS: [&str; 29] = [
    "brand",
    "filament.name",
    "filament.material",
    "filament.diameter_tolerance",
    "filament.density",
    "filament.nozzle",
    "filament.bed",
    "filament.chamber",
    "filament.drying",
    "filament.fan",
    "filament.max_flow",
    "filament.print_speed",
    "filament.enclosure",
    "filament.min_nozzle",
    "filament.shore_hardness",
    "color.name",
    "color.hex",
    "color.hexes",
    "color.transmission_distance",
    "color.lab",
    "color.ral",
    "color.pantone",
    "color.traits",
    "size.weight",
    "size.diameter",
    "size.empty_spool_weight",
    "size.barcode",
    "size.sku",
    "size.spool",
];

const DATASHEET: &str = "datasheet.";

/// A spool's values, and which of them are its own.
#[derive(Debug, Clone, PartialEq)]
pub struct Effective {
    pub details: Details,
    /// The keys of the values edited on the spool.
    pub yours: BTreeSet<String>,
}

/// A data sheet result as an edit gives it: a value, a range or a bound, or both.
#[derive(Deserialize)]
struct Result {
    #[serde(default)]
    value: Option<f64>,
    unit: String,
    #[serde(default)]
    plus_minus: Option<f64>,
    #[serde(default)]
    low: Option<f64>,
    #[serde(default)]
    high: Option<f64>,
    #[serde(default)]
    approximate: bool,
    #[serde(default)]
    made: Option<Made>,
    #[serde(default)]
    standard: Option<String>,
}

impl Details {
    /// The copy with `edits` in place of its values. Refuses, in words, an edit of a field there
    /// is none of, or a value that field cannot hold.
    pub fn effective(&self, edits: &Edits) -> std::result::Result<Effective, String> {
        let mut value = serde_json::to_value(self).map_err(|error| error.to_string())?;
        let mut datasheet = self.filament.datasheet.clone();
        for (key, edit) in edits {
            match key.strip_prefix(DATASHEET) {
                Some(result) => edit_result(&mut datasheet, result, edit)?,
                None if FIELDS.contains(&key.as_str()) => {
                    let pointer = format!("/{}", key.replace('.', "/"));
                    let field = value.pointer_mut(&pointer).ok_or_else(|| unknown(key))?;
                    *field = edit.clone();
                }
                None => return Err(unknown(key)),
            }
        }
        let mut details: Details = serde_json::from_value(value)
            .map_err(|error| format!("A value edited on this spool does not fit: {error}"))?;
        details.filament.datasheet = datasheet;
        // A spool is one diameter, so an edited one is the diameter it shows everywhere, not only
        // its size's: the lists read the filament's diameters.
        if edits.contains_key("size.diameter")
            && let Some(diameter) = details.size.diameter
        {
            details.filament.diameters = vec![diameter];
        }
        Ok(Effective {
            details,
            yours: edits.keys().cloned().collect(),
        })
    }
}

fn unknown(key: &str) -> String {
    format!("A spool has no value called {key}.")
}

/// Puts the result `key` names (`tensile_strength.XY`) in `datasheet`, or takes it out.
fn edit_result(
    datasheet: &mut Vec<MeasurementDetails>,
    key: &str,
    edit: &Value,
) -> std::result::Result<(), String> {
    let (property, direction) = result_key(key)?;
    let at = datasheet
        .iter()
        .position(|known| known.property == property && known.direction == direction);
    if edit.is_null() {
        if let Some(at) = at {
            datasheet.remove(at);
        }
        return Ok(());
    }
    let measurement = typed_result(property, direction, key, edit)?;
    match at {
        Some(at) => datasheet[at] = measurement,
        None => datasheet.push(measurement),
    }
    Ok(())
}

/// The property and direction a result's key (`tensile_strength.XY`, or `.-` for none) names.
fn result_key(key: &str) -> std::result::Result<(&str, Option<String>), String> {
    let (property, direction) = key
        .rsplit_once('.')
        .filter(|(property, direction)| {
            !property.is_empty() && matches!(*direction, "XY" | "Z" | "-")
        })
        .ok_or_else(|| unknown(&format!("{DATASHEET}{key}")))?;
    Ok((property, (direction != "-").then(|| direction.to_string())))
}

/// The result an edit gives, as the person's own. Refuses one with neither a value nor a range or
/// bound, and a range whose lowest is above its highest.
fn typed_result(
    property: &str,
    direction: Option<String>,
    key: &str,
    edit: &Value,
) -> std::result::Result<MeasurementDetails, String> {
    let result: Result = serde_json::from_value(edit.clone())
        .map_err(|error| format!("The data sheet value {key} does not fit: {error}"))?;
    if result.value.is_none() && result.low.is_none() && result.high.is_none() {
        return Err(format!(
            "The data sheet value {key} needs a value, a range or a bound."
        ));
    }
    if let (Some(low), Some(high)) = (result.low, result.high)
        && low > high
    {
        return Err(format!(
            "The data sheet value {key} has its lowest, {low}, above its highest, {high}."
        ));
    }
    Ok(MeasurementDetails {
        property: property.to_string(),
        direction,
        value: result.value,
        plus_minus: result.plus_minus,
        low: result.low,
        high: result.high,
        approximate: result.approximate,
        made: result.made,
        unit: result.unit,
        standard: result.standard,
        source: None,
    })
}

/// The fields whose values differ between two copies, by the keys edits use, with `datasheet`
/// for any change to the data sheet results, `sizes` for the sizes sold, `sources` for where
/// values came from, and `other` for anything else copied. The catalog version and the credit are
/// not compared.
pub fn changed(before: &Details, after: &Details) -> Vec<String> {
    let flat = |details: &Details| serde_json::to_value(details).unwrap_or(Value::Null);
    let (old, new) = (flat(before), flat(after));
    let pointer = |key: &str| format!("/{}", key.replace('.', "/"));
    let mut keys: Vec<String> = FIELDS
        .iter()
        .filter(|key| old.pointer(&pointer(key)) != new.pointer(&pointer(key)))
        .map(|key| (*key).to_string())
        .collect();
    let rest = [
        (
            "datasheet",
            before.filament.datasheet != after.filament.datasheet,
        ),
        ("sizes", before.sizes != after.sizes),
        (
            "sources",
            before.filament.sources != after.filament.sources
                || before.color.sources != after.color.sources
                || before.size.sources != after.size.sources,
        ),
    ];
    keys.extend(
        rest.into_iter()
            .filter(|(_, differs)| *differs)
            .map(|(key, _)| key.to_string()),
    );
    // What is left once every named field, the version and the credit are blanked.
    let named = FIELDS.iter().map(|key| pointer(key)).chain(
        [
            "/catalog_version",
            "/credit",
            "/filament/datasheet",
            "/sizes",
            "/filament/sources",
            "/color/sources",
            "/size/sources",
        ]
        .map(String::from),
    );
    let (mut old_rest, mut new_rest) = (old, new);
    for path in named {
        for rest in [&mut old_rest, &mut new_rest] {
            if let Some(value) = rest.pointer_mut(&path) {
                *value = Value::Null;
            }
        }
    }
    if old_rest != new_rest {
        keys.push("other".to_string());
    }
    keys
}
