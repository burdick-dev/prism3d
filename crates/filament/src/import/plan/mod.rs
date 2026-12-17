//! What an import would do with a file (#123, step 8), for the four steps a person goes through:
//! File, Filaments, Places, and Check and import. Nothing here reads or writes the database: the
//! filament service reads what you already have into [`Yours`], and the same file with the same
//! [`Yours`] always gives the same [`Preview`], so the import itself can work it out again.
//!
//! Spools already in Prism3D are listed in [`Preview::already_here`] and left out of the
//! filaments, values that differ, refills and places. The file's own counts include them.

mod differ;
mod filaments;
mod file;
mod here;
mod places;
mod refills;

use std::collections::HashMap;

use rust_decimal::Decimal;
use serde::Serialize;
use uuid::Uuid;

pub use differ::Choice;
pub use differ::Differences;
pub use differ::Differing;
pub use differ::Value;
pub use filaments::By;
pub use filaments::Filament;
pub use filaments::Match;
pub use file::FileSummary;
pub use file::Prices;
pub use here::AlreadyHere;
pub use here::Duplicate;
pub use here::Lookalike;
pub use here::Reason;
pub use here::tag_key;
pub use places::Location;
pub use places::PlaceRef;
pub use places::Places;
pub use places::Placing;
pub use refills::RefillWeight;

pub(crate) use filaments::squashed;

use super::ImportedSpool;
use super::Source;
use crate::catalog::Catalog;
use crate::catalog::Error;

/// What you already have, as the preview compares the file with it.
#[derive(Debug, Clone, Default)]
pub struct Yours {
    /// Every place, in your order: storage, dryers, AMS units and external holders.
    pub places: Vec<YourPlace>,
    /// The workshop's printers, by name.
    pub printers: Vec<String>,
    /// Spools an earlier import from this file's app added: its id there, and the spool's code.
    pub imported: HashMap<String, String>,
    /// NFC and RFID tags linked to a spool now, by [`tag_key`], and the spool's code.
    pub tags: HashMap<String, String>,
    /// Spools in stock that no import added and that are linked to a catalog color.
    pub hand_added: Vec<HandAdded>,
    pub reusable_spools: Vec<ReusableSpool>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct YourPlace {
    pub id: Uuid,
    /// What names it to the person and in their choices.
    pub code: String,
    /// As a person reads it: an external holder by its printer and label.
    pub name: String,
    /// `shelf`, `cabinet`, `dryer`, `ams` or `external`.
    pub kind: String,
    /// How many spools in stock are in it.
    pub spools: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct HandAdded {
    pub code: String,
    pub color_id: String,
    pub starting_grams: Decimal,
    pub remaining_grams: Decimal,
}

/// A reusable spool type: a name and an empty weight.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ReusableSpool {
    pub id: Uuid,
    pub name: String,
    pub empty_grams: Decimal,
}

/// Everything the four import steps show.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Preview {
    pub file: FileSummary,
    pub filaments: Vec<Filament>,
    /// Filaments whose spools disagree on a value, in the order of `filaments`.
    pub differences: Vec<Differences>,
    /// Refills by their empty-spool weight, the most refills first.
    pub refills: Vec<RefillWeight>,
    pub places: Places,
    pub already_here: Vec<AlreadyHere>,
    pub likely_duplicates: Vec<Duplicate>,
    pub summary: Summary,
}

/// The counts on step 4's tiles.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Summary {
    /// Filaments matched to one catalog color, and their spools.
    pub matched_filaments: usize,
    pub matched_spools: usize,
    /// Filaments a person matches or keeps as custom spools, and their spools.
    pub to_match_filaments: usize,
    pub to_match_spools: usize,
    /// Distinct locations in the file, and of those, ones close to yours, new ones and printers.
    pub places: usize,
    pub places_to_check: usize,
    pub places_to_create: usize,
    pub places_on_printer: usize,
    /// Spools that come in not placed: no location in the file.
    pub not_placed: usize,
    pub already_here: usize,
    pub likely_duplicates: usize,
}

/// What importing `spools`, read from a `source` file, would do, given what you have.
pub fn preview(
    source: Source,
    spools: &[ImportedSpool],
    catalog: &Catalog,
    yours: &Yours,
) -> Result<Preview, Error> {
    let already_here = here::already_here(spools, yours);
    let skipped: Vec<bool> = spools
        .iter()
        .map(|spool| {
            already_here
                .iter()
                .any(|here| here.source_id == spool.source_id)
        })
        .collect();
    let file = file::summary(source, spools);
    let groups = filaments::groups(spools, |at| !skipped[at]);
    let filaments = filaments::matched(spools, &groups, catalog)?;
    let differences = differ::differences(spools, &groups);
    let kept: Vec<&ImportedSpool> = spools
        .iter()
        .zip(&skipped)
        .filter_map(|(spool, skip)| (!skip).then_some(spool))
        .collect();
    let refills = refills::by_weight(&kept, &yours.reusable_spools);
    let places = places::places(&kept, yours);
    let likely_duplicates = here::duplicates(spools, &groups, &filaments, yours);
    let summary = summary(
        &filaments,
        &places,
        already_here.len(),
        likely_duplicates.len(),
    );
    Ok(Preview {
        file,
        filaments,
        differences,
        refills,
        places,
        already_here,
        likely_duplicates,
        summary,
    })
}

fn summary(
    filaments: &[Filament],
    places: &Places,
    already_here: usize,
    likely_duplicates: usize,
) -> Summary {
    let (matched, to_match): (Vec<&Filament>, Vec<&Filament>) = filaments
        .iter()
        .partition(|filament| matches!(filament.found, Match::Matched { .. }));
    let spools = |list: &[&Filament]| list.iter().map(|filament| filament.spools).sum();
    let count = |kind: fn(&Placing) -> bool| {
        places
            .locations
            .iter()
            .filter(|location| kind(&location.placing))
            .count()
    };
    Summary {
        matched_filaments: matched.len(),
        matched_spools: spools(&matched),
        to_match_filaments: to_match.len(),
        to_match_spools: spools(&to_match),
        places: places.locations.len(),
        places_to_check: count(|placing| matches!(placing, Placing::Close { .. })),
        places_to_create: count(|placing| matches!(placing, Placing::New)),
        places_on_printer: count(|placing| matches!(placing, Placing::OnPrinter)),
        not_placed: places.not_placed,
        already_here,
        likely_duplicates,
    }
}

/// Each value `spools` have, in the order the file first has it, with the ids of the spools that
/// have it.
fn tally<'a, T: PartialEq>(
    spools: impl Iterator<Item = (T, &'a ImportedSpool)>,
) -> Vec<(T, Vec<String>)> {
    let mut tallied: Vec<(T, Vec<String>)> = Vec::new();
    for (value, spool) in spools {
        let id = spool.source_id.clone();
        match tallied.iter_mut().find(|(known, _)| *known == value) {
            Some((_, ids)) => ids.push(id),
            None => tallied.push((value, vec![id])),
        }
    }
    tallied
}
