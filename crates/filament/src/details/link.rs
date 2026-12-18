//! Linking a custom spool to a catalog color (#123): which of its values differ from the
//! catalog's, and which it keeps as its own once its copy is the catalog's. A value the person
//! keeps, and a value only the spool has, become edits; the rest come from the catalog.

use serde_json::Value;
use serde_json::json;

use super::Details;
use super::Edits;
use super::effective::FIELDS;

/// A value the spool and the catalog both have, and have differently, by the key edits use.
#[derive(Debug, Clone, PartialEq)]
pub struct Difference {
    pub key: String,
    pub spool: Value,
    pub catalog: Value,
}

/// Every value `details` has, by the key edits use, in the order Edit details lists them: the
/// fields, then the data sheet results. A data sheet result's value is the one an edit gives it.
/// Nothing, an empty text and an empty list are not values.
pub fn values(details: &Details) -> Vec<(String, Value)> {
    let flat = serde_json::to_value(details).unwrap_or(Value::Null);
    let fields = FIELDS.iter().filter_map(|key| {
        let value = flat.pointer(&format!("/{}", key.replace('.', "/")))?;
        known(value).then(|| ((*key).to_string(), value.clone()))
    });
    let results = details.filament.datasheet.iter().map(|result| {
        let direction = result.direction.as_deref().unwrap_or("-");
        let key = format!("datasheet.{}.{direction}", result.property);
        let value = json!({
            "value": result.value,
            "unit": result.unit,
            "plus_minus": result.plus_minus,
            "low": result.low,
            "high": result.high,
            "approximate": result.approximate,
            "made": result.made,
            "standard": result.standard,
        });
        (key, value)
    });
    fields.chain(results).collect()
}

fn known(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::String(text) => !text.trim().is_empty(),
        Value::Array(items) => !items.is_empty(),
        _ => true,
    }
}

fn find<'a>(values: &'a [(String, Value)], key: &str) -> Option<&'a Value> {
    values
        .iter()
        .find(|(known, _)| known == key)
        .map(|(_, value)| value)
}

/// The values `spool` and `catalog` both have and that differ, in the order of [`values`].
pub fn differences(spool: &Details, catalog: &Details) -> Vec<Difference> {
    let theirs = values(catalog);
    values(spool)
        .into_iter()
        .filter_map(|(key, value)| {
            let catalog = find(&theirs, &key)?;
            (*catalog != value).then(|| Difference {
                key,
                spool: value,
                catalog: catalog.clone(),
            })
        })
        .collect()
}

/// The edits `spool` has once linked to `catalog`: each value only it has, and each of the
/// [`differences`] that `keep` keeps.
pub fn kept(spool: &Details, catalog: &Details, keep: impl Fn(&Difference) -> bool) -> Edits {
    let theirs = values(catalog);
    values(spool)
        .into_iter()
        .filter(|(key, value)| match find(&theirs, key) {
            None => true,
            Some(catalog) => {
                catalog != value
                    && keep(&Difference {
                        key: key.clone(),
                        spool: value.clone(),
                        catalog: catalog.clone(),
                    })
            }
        })
        .collect()
}
