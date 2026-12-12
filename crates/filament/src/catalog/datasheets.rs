//! Makers' own technical data sheets, as burdick-dev/prism3d-filament-catalog publishes them
//! (`datasheets.json`). A maker's sheet is more authoritative than any open database, so each value
//! a record has replaces the catalog's and names the sheet as its source (ADR 0016, Amendment 1).
//!
//! A record names the Open Filament Database filament it is for. A record whose filament the
//! catalog does not have is left out and reported.

use std::collections::HashMap;
use std::collections::HashSet;

use serde::Deserialize;

use super::Drying;
use super::Filament;
use super::Measurement;
use super::Range;
use super::Source;

const MAKER: Source = Source::MakerDataSheet;

/// The published file. Only the fields the catalog shows are read.
#[derive(Debug, Deserialize)]
pub(super) struct Published {
    #[serde(default)]
    records: Vec<Record>,
}

/// What one maker's sheet says about one filament.
#[derive(Debug, Deserialize)]
struct Record {
    /// The Open Filament Database filament id.
    filament: String,
    sheet: Sheet,
    density: Option<f64>,
    nozzle: Option<Ends>,
    bed: Option<Ends>,
    chamber: Option<Ends>,
    drying: Option<DryingIn>,
    fan: Option<Ends>,
    print_speed: Option<Ends>,
    min_nozzle: Option<f64>,
    #[serde(default)]
    measurements: Vec<Result>,
}

#[derive(Debug, Deserialize)]
struct Sheet {
    url: String,
}

#[derive(Debug, Deserialize)]
struct Ends {
    min: Option<f64>,
    max: Option<f64>,
}

impl Ends {
    fn range(ends: Option<Self>) -> Option<Range> {
        ends.and_then(|ends| Range::of(ends.min, ends.max))
    }
}

#[derive(Debug, Deserialize)]
struct DryingIn {
    temperature: Option<f64>,
    hours: Option<f64>,
}

#[derive(Debug, Deserialize)]
struct Result {
    property: String,
    direction: Option<String>,
    value: f64,
    plus_minus: Option<f64>,
    unit: String,
    standard: Option<String>,
}

/// Puts each record's values into its filament. Answers whether any record was used, and the
/// filaments named that the catalog does not have.
pub(super) fn apply(filaments: &mut [Filament], published: Published) -> (bool, Vec<String>) {
    let at: HashMap<String, usize> = filaments
        .iter()
        .enumerate()
        .map(|(at, filament)| (filament.id.clone(), at))
        .collect();
    let mut used = false;
    let mut strays = Vec::new();
    for record in published.records {
        match at.get(&record.filament) {
            Some(&at) => {
                take(&mut filaments[at], record);
                used = true;
            }
            None => strays.push(record.filament),
        }
    }
    (used, strays)
}

fn take(filament: &mut Filament, record: Record) {
    let sources = &mut filament.sources;
    sources.claim("density", &mut filament.density, record.density, MAKER);
    let nozzle = Ends::range(record.nozzle);
    sources.claim("nozzle", &mut filament.nozzle, nozzle, MAKER);
    let bed = Ends::range(record.bed);
    sources.claim("bed", &mut filament.bed, bed, MAKER);
    let chamber = Ends::range(record.chamber);
    sources.claim("chamber", &mut filament.chamber, chamber, MAKER);
    let drying = record
        .drying
        .and_then(|drying| Drying::of(drying.temperature, drying.hours));
    sources.claim("drying", &mut filament.drying, drying, MAKER);
    let fan = Ends::range(record.fan);
    sources.claim("fan", &mut filament.fan, fan, MAKER);
    let speed = Ends::range(record.print_speed);
    sources.claim("print_speed", &mut filament.print_speed, speed, MAKER);
    let min_nozzle = record.min_nozzle;
    sources.claim("min_nozzle", &mut filament.min_nozzle, min_nozzle, MAKER);
    let url = Some(record.sheet.url);
    sources.claim("data_sheet_url", &mut filament.data_sheet_url, url, MAKER);
    results(filament, record.measurements);
}

/// The sheet's results, then each result the catalog already had for a property and direction the
/// sheet does not give.
fn results(filament: &mut Filament, offered: Vec<Result>) {
    if offered.is_empty() {
        return;
    }
    let mut merged: Vec<Measurement> = offered
        .into_iter()
        .map(|result| Measurement {
            property: result.property,
            direction: result.direction,
            value: result.value,
            plus_minus: result.plus_minus,
            unit: result.unit,
            standard: result.standard,
            source: MAKER,
        })
        .collect();
    let given: HashSet<(String, Option<String>)> = merged
        .iter()
        .map(|result| (result.property.clone(), result.direction.clone()))
        .collect();
    merged.extend(
        filament
            .datasheet
            .drain(..)
            .filter(|result| !given.contains(&(result.property.clone(), result.direction.clone()))),
    );
    filament.datasheet = merged;
    filament.sources.set("datasheet", MAKER);
}
