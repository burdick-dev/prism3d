//! Step 2's Values that differ: spools of one filament in the file that disagree on a value of the
//! filament, which goes into each spool's copy of its filament and color. Each value gets one
//! choice per distinct value, with the spools that have it; the most common is preselected, the
//! first in the file on a tie. Only spools that have the value count, so a value only some spools
//! have is not asked about. Price, seller, how it was bought, what is left, where it is, notes and
//! lot are each spool's own and are not asked about.

use rust_decimal::Decimal;
use serde::Deserialize;
use serde::Serialize;

use super::filaments::Group;
use super::tally;
use crate::import::ImportedSpool;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Differences {
    /// The filament's key, as in its step 2 entry.
    pub filament: String,
    pub values: Vec<Differing>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Differing {
    /// `hex`, `td`, `material`, `nozzle_temp`, `bed_temp`, `diameter_mm`, `net_weight_grams`,
    /// `empty_spool_weight_grams` or `density`.
    pub field: &'static str,
    /// The most common first, then in the order the file first has each.
    pub choices: Vec<Choice>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Choice {
    pub value: Value,
    pub spools: usize,
    pub source_ids: Vec<String>,
    pub preselected: bool,
}

/// A value as the file gives it. A number is compared by its value, so 60 and 60.0 are one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Value {
    Text(String),
    Number(Decimal),
}

impl Value {
    /// The value as the preview compares it: a number without trailing zeros.
    pub fn normalized(self) -> Self {
        match self {
            Self::Number(number) => Self::Number(number.normalize()),
            text => text,
        }
    }
}

type Read = fn(&ImportedSpool) -> Option<Value>;

fn number(value: Option<Decimal>) -> Option<Value> {
    value.map(|value| Value::Number(value.normalize()))
}

/// The values asked about, in the order they are shown.
const FIELDS: [(&str, Read); 9] = [
    ("hex", |spool| {
        (!spool.hexes.is_empty()).then(|| Value::Text(spool.hexes.join(",").to_ascii_uppercase()))
    }),
    ("td", |spool| number(spool.td)),
    ("material", |spool| spool.material.clone().map(Value::Text)),
    ("nozzle_temp", |spool| number(spool.nozzle_temp)),
    ("bed_temp", |spool| number(spool.bed_temp)),
    ("diameter_mm", |spool| number(spool.diameter_mm)),
    ("net_weight_grams", |spool| number(spool.net_weight_grams)),
    ("empty_spool_weight_grams", |spool| {
        number(spool.empty_spool_weight_grams)
    }),
    ("density", |spool| number(spool.density)),
];

pub(super) fn differences(spools: &[ImportedSpool], groups: &[Group]) -> Vec<Differences> {
    groups
        .iter()
        .filter_map(|group| {
            let members: Vec<&ImportedSpool> =
                group.members.iter().map(|at| &spools[*at]).collect();
            let values: Vec<Differing> = FIELDS
                .iter()
                .filter_map(|(field, read)| differing(field, *read, &members))
                .collect();
            (!values.is_empty()).then(|| Differences {
                filament: group.key.clone(),
                values,
            })
        })
        .collect()
}

fn differing(field: &'static str, read: Read, spools: &[&ImportedSpool]) -> Option<Differing> {
    let values = spools
        .iter()
        .filter_map(|spool| read(spool).map(|value| (value, *spool)));
    let mut choices: Vec<Choice> = tally(values).into_iter().map(Choice::of).collect();
    if choices.len() < 2 {
        return None;
    }
    // A stable sort keeps file order among values with as many spools.
    choices.sort_by_key(|choice| std::cmp::Reverse(choice.spools));
    choices[0].preselected = true;
    Some(Differing { field, choices })
}

impl Choice {
    fn of((value, source_ids): (Value, Vec<String>)) -> Self {
        Self {
            value,
            spools: source_ids.len(),
            source_ids,
            preselected: false,
        }
    }
}
