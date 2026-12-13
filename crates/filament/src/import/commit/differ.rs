//! Step 2's Values that differ, chosen: each value the spools of one filament disagree on becomes
//! the chosen one, or the preselected one, on every spool of that filament.

use std::collections::BTreeMap;
use std::collections::HashMap;

use rust_decimal::Decimal;

use super::known;
use super::refused;
use crate::catalog::Error;
use crate::import::ImportedSpool;
use crate::import::plan::Differences;
use crate::import::plan::Differing;
use crate::import::plan::Preview;
use crate::import::plan::Value;

type Set = fn(&mut ImportedSpool, &Value);

/// How each value the preview asks about is set on a spool.
const SETTERS: [(&str, Set); 9] = [
    ("hex", |spool, value| spool.hexes = hexes(value)),
    ("td", |spool, value| spool.td = number(value)),
    ("material", |spool, value| spool.material = text(value)),
    ("nozzle_temp", |spool, value| {
        spool.nozzle_temp = number(value)
    }),
    ("bed_temp", |spool, value| spool.bed_temp = number(value)),
    ("diameter_mm", |spool, value| {
        spool.diameter_mm = number(value)
    }),
    ("net_weight_grams", |spool, value| {
        spool.net_weight_grams = number(value);
    }),
    ("empty_spool_weight_grams", |spool, value| {
        spool.empty_spool_weight_grams = number(value);
    }),
    ("density", |spool, value| spool.density = number(value)),
];

type Chosen = BTreeMap<String, BTreeMap<String, Value>>;

/// `spools` with the chosen values set on every spool of their filament. Refuses a choice for a
/// filament or value the preview does not ask about, and a value that is not one of its choices.
pub(super) fn chosen(
    spools: &[ImportedSpool],
    preview: &Preview,
    chosen: &Chosen,
) -> Result<Vec<ImportedSpool>, Error> {
    let differ = |key: &str| preview.differences.iter().any(|d| d.filament == key);
    known(chosen.keys(), differ, |key| {
        format!("The spools of {key} do not differ.")
    })?;
    let mut set: HashMap<&str, Vec<(Set, Value)>> = HashMap::new();
    for differences in &preview.differences {
        let values = values(differences, chosen.get(&differences.filament))?;
        for source_id in source_ids(preview, &differences.filament) {
            set.insert(source_id, values.clone());
        }
    }
    Ok(spools.iter().map(|spool| with(spool, &set)).collect())
}

/// The ids of the spools of the filament `key`.
fn source_ids<'a>(preview: &'a Preview, key: &str) -> impl Iterator<Item = &'a str> {
    preview
        .filaments
        .iter()
        .filter(move |filament| filament.key == key)
        .flat_map(|filament| filament.source_ids.iter().map(String::as_str))
}

/// Each value of one filament, set as chosen.
fn values(
    differences: &Differences,
    chosen: Option<&BTreeMap<String, Value>>,
) -> Result<Vec<(Set, Value)>, Error> {
    let empty = BTreeMap::new();
    let chosen = chosen.unwrap_or(&empty);
    let asked = |field: &str| differences.values.iter().any(|v| v.field == field);
    known(chosen.keys(), asked, |field| {
        format!(
            "The spools of {} do not differ on {field}.",
            differences.filament
        )
    })?;
    SETTERS
        .iter()
        .filter_map(|(field, set)| {
            let differing = differences.values.iter().find(|v| v.field == *field)?;
            Some(value(differing, chosen.get(*field)).map(|value| (*set, value)))
        })
        .collect()
}

/// The value chosen, when it is one of the choices, or the preselected one.
fn value(differing: &Differing, chosen: Option<&Value>) -> Result<Value, Error> {
    let wanted = |choice: &&crate::import::plan::Choice| match chosen {
        Some(value) => choice.value == value.clone().normalized(),
        None => choice.preselected,
    };
    differing
        .choices
        .iter()
        .find(wanted)
        .map(|choice| choice.value.clone())
        .ok_or_else(|| {
            refused(format!(
                "That {} is not one of the choices.",
                differing.field
            ))
        })
}

fn with(spool: &ImportedSpool, set: &HashMap<&str, Vec<(Set, Value)>>) -> ImportedSpool {
    let mut spool = spool.clone();
    for (set, value) in set.get(spool.source_id.as_str()).into_iter().flatten() {
        set(&mut spool, value);
    }
    spool
}

fn number(value: &Value) -> Option<Decimal> {
    text(value)?.parse().ok()
}

fn text(value: &Value) -> Option<String> {
    match value {
        Value::Text(text) => Some(text.clone()),
        Value::Number(number) => Some(number.to_string()),
    }
}

fn hexes(value: &Value) -> Vec<String> {
    text(value)
        .map(|hexes| hexes.split(',').map(str::to_string).collect())
        .unwrap_or_default()
}
