//! A spool's values as it shows them: its copy, with the values edited on the spool in place of
//! the copied ones. An edited value is the person's own ("yours") and stays when the catalog
//! changes.

use std::collections::BTreeMap;
use std::collections::BTreeSet;

use serde::Deserialize;
use serde_json::Value;

use super::Details;
use super::MeasurementDetails;
use crate::catalog::Amount;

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

/// A data sheet result as an edit gives it: a value, a range or a bound, with its unit.
#[derive(Deserialize)]
struct Result {
    #[serde(flatten)]
    amount: Amount,
    unit: String,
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
                Some(result) => {
                    edit_result(&mut datasheet, result, edit).map_err(|unfit| unfit.to_string())?
                }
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
    Unfit::Unknown(key.to_string()).to_string()
}

/// Why an edit of a data sheet result was refused.
#[derive(Debug, PartialEq, Eq)]
enum Unfit {
    /// A spool has no value with this key.
    Unknown(String),
    /// The edit of the result with `key` does not read as a result, and why.
    Shape { key: String, why: String },
    /// The edit of the result with `key` reads, but its amount is at `fault`.
    Amount { key: String, fault: String },
}

impl std::fmt::Display for Unfit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unknown(key) => write!(f, "A spool has no value called {key}."),
            Self::Shape { key, why } => {
                write!(f, "The data sheet value {key} does not fit: {why}")
            }
            Self::Amount { key, fault } => write!(f, "The data sheet value {key} {fault}."),
        }
    }
}

/// Puts the result `key` names (`tensile_strength.XY`) in `datasheet`, or takes it out.
fn edit_result(
    datasheet: &mut Vec<MeasurementDetails>,
    key: &str,
    edit: &Value,
) -> std::result::Result<(), Unfit> {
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
fn result_key(key: &str) -> std::result::Result<(&str, Option<String>), Unfit> {
    let (property, direction) = key
        .rsplit_once('.')
        .filter(|(property, direction)| {
            !property.is_empty() && matches!(*direction, "XY" | "Z" | "-")
        })
        .ok_or_else(|| Unfit::Unknown(format!("{DATASHEET}{key}")))?;
    Ok((property, (direction != "-").then(|| direction.to_string())))
}

/// The result an edit gives, as the person's own. Refuses one with neither a value nor a range or
/// bound, and a range whose lowest is above its highest.
fn typed_result(
    property: &str,
    direction: Option<String>,
    key: &str,
    edit: &Value,
) -> std::result::Result<MeasurementDetails, Unfit> {
    let result: Result = serde_json::from_value(edit.clone()).map_err(|error| Unfit::Shape {
        key: key.to_string(),
        why: error.to_string(),
    })?;
    if let Some(fault) = result.amount.fault() {
        return Err(Unfit::Amount {
            key: key.to_string(),
            fault: fault.to_string(),
        });
    }
    Ok(MeasurementDetails {
        property: property.to_string(),
        direction,
        amount: result.amount,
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

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::MeasurementDetails;
    use super::Unfit;
    use super::edit_result;

    fn tensile(value: f64) -> MeasurementDetails {
        let mut result = MeasurementDetails {
            property: "tensile_strength".to_string(),
            direction: Some("XY".to_string()),
            unit: "MPa".to_string(),
            ..MeasurementDetails::default()
        };
        result.amount.value = Some(value);
        result
    }

    #[test]
    fn an_edit_puts_a_result_in_changes_it_or_takes_it_out() {
        let mut datasheet = vec![tensile(50.0)];
        let range = json!({ "low": 48, "high": 55, "unit": "MPa" });
        edit_result(&mut datasheet, "tensile_strength.XY", &range).expect("fits");
        assert_eq!(datasheet.len(), 1);
        assert_eq!(
            (datasheet[0].amount.low, datasheet[0].amount.high),
            (Some(48.0), Some(55.0))
        );
        assert_eq!(datasheet[0].source, None);
        let vicat = json!({ "value": 85, "unit": "°C", "approximate": true });
        edit_result(&mut datasheet, "vicat_softening.-", &vicat).expect("fits");
        assert_eq!(datasheet[1].direction, None);
        assert!(datasheet[1].amount.approximate);
        edit_result(&mut datasheet, "tensile_strength.XY", &json!(null)).expect("fits");
        assert_eq!(datasheet.len(), 1);
        assert_eq!(datasheet[0].property, "vicat_softening");
    }

    #[test]
    fn an_edit_refuses_a_result_it_cannot_hold() {
        let mut datasheet = vec![tensile(50.0)];
        let refused = |datasheet: &mut Vec<MeasurementDetails>, key: &str, edit| {
            edit_result(datasheet, key, &edit).expect_err("refused")
        };
        assert_eq!(
            refused(
                &mut datasheet,
                "tensile_strength.XY",
                json!({ "low": 55, "high": 48, "unit": "MPa" })
            )
            .to_string(),
            "The data sheet value tensile_strength.XY has its lowest, 55, above its highest, 48."
        );
        assert_eq!(
            refused(
                &mut datasheet,
                "tensile_strength.XY",
                json!({ "unit": "MPa" })
            )
            .to_string(),
            "The data sheet value tensile_strength.XY needs a value, a range or a bound."
        );
        let unitless = refused(&mut datasheet, "tensile_strength.XY", json!({ "value": 1 }));
        assert!(
            matches!(&unitless, Unfit::Shape { key, .. } if key == "tensile_strength.XY"),
            "{unitless}"
        );
        assert_eq!(
            refused(
                &mut datasheet,
                "tensile_strength.sideways",
                json!({ "value": 1, "unit": "MPa" })
            )
            .to_string(),
            "A spool has no value called datasheet.tensile_strength.sideways."
        );
        assert_eq!(datasheet, vec![tensile(50.0)]);
    }
}
