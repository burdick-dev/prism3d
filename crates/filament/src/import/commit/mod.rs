//! Importing a file (#123, step 8): the person's choices from the four steps, applied to the
//! file's [`Preview`], as the spools, places and reusable spool types the filament service stores
//! in one transaction. Nothing here reads or writes the database. A choice that does not fit the
//! preview is refused in words, and then nothing is stored.
//!
//! What each spool gets:
//! - its filament: the catalog color chosen for its filament, or a custom spool, with the file's
//!   values (and the values that differ, as chosen) as its own values;
//! - its starting weight: the file's, else the smallest size its catalog color (or, for a custom
//!   spool, its catalog filament) is sold in that holds what is left, else 1 kg; never less than
//!   what is left;
//! - what is left: the file's, else its starting weight; a spool the file marks used up, or with
//!   0 g left, comes in used up;
//! - its place, by its location's choice; a used-up spool is not placed;
//! - its notes: the file's notes, its purchase notes, then each value Prism3D has no field for as
//!   a "Label: value" line ([`notes`]).

mod choices;
mod details;
mod differ;
mod filaments;
mod notes;
mod places;
mod prune;
mod refills;
mod spools;
mod values;

use std::collections::HashSet;

use chrono::NaiveDate;
use rust_decimal::Decimal;
use uuid::Uuid;

pub use choices::Choices;
pub use choices::FilamentChoice;
pub use choices::HolderChoice;
pub use choices::PlaceChoice;
pub use choices::PrinterChoice;
pub use choices::RefillChoice;

use super::ImportedSpool;
use super::plan::Preview;
use super::plan::Yours;
use super::plan::tag_key;
use crate::catalog::Catalog;
use crate::catalog::Error;
use crate::details::Details;
use crate::details::Edits;
use crate::spool::BoughtAs;
use crate::spool::Price;

/// Everything an import stores.
#[derive(Debug, Clone, PartialEq)]
pub struct Commit {
    /// The spools to add, in file order.
    pub spools: Vec<NewSpool>,
    /// The names of the shelves to add, which [`Target::New`] counts from 0.
    pub places: Vec<String>,
    /// The reusable spool types to add, a name and an empty weight, which [`Holder::New`] counts.
    pub reusable_spools: Vec<(String, Decimal)>,
    /// Spools in the file that are not added: already here, unticked, or used up when used-up
    /// spools are left out.
    pub skipped: usize,
}

/// One spool to add.
#[derive(Debug, Clone, PartialEq)]
pub struct NewSpool {
    pub source_id: String,
    /// The catalog color it is linked to; `None` for a custom spool.
    pub catalog_id: Option<Uuid>,
    pub details: Details,
    /// Its own values: the file's, where they differ from the catalog's.
    pub edits: Edits,
    pub starting_grams: Decimal,
    pub remaining_grams: Decimal,
    pub bought_as: BoughtAs,
    pub own_spool_grams: Option<Decimal>,
    /// The reusable spool type a refill sits on.
    pub holder: Option<Holder>,
    pub price: Option<Price>,
    pub seller: Option<String>,
    pub bought_on: Option<NaiveDate>,
    pub lot: Option<String>,
    pub notes: Option<String>,
    pub place: Option<Target>,
    pub used_up: bool,
    /// NFC tag UIDs no spool has yet.
    pub tags: Vec<String>,
}

/// Something a spool refers to that is yours, or that the import adds, by its place in
/// [`Commit::places`] or [`Commit::reusable_spools`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ref {
    Yours(Uuid),
    New(usize),
}

/// Where a spool goes: one of your places, or one the import adds.
pub type Target = Ref;

/// The reusable spool type a refill goes on: one of yours, or one the import adds.
pub type Holder = Ref;

/// What importing `spools`, whose preview is `preview`, stores with the person's `choices`.
pub fn commit(
    spools: &[ImportedSpool],
    preview: &Preview,
    choices: &Choices,
    yours: &Yours,
    catalog: &Catalog,
) -> Result<Commit, Error> {
    let kept = kept(spools, preview, choices)?;
    let spools = differ::chosen(&kept, preview, &choices.differences)?;
    let decided = spools::Decided {
        catalog,
        filaments: filaments::chosen(preview, &choices.filaments, catalog)?,
        places: places::chosen(preview, choices, yours)?,
        holders: refills::chosen(preview, &choices.refills, &yours.reusable_spools)?,
        currency: currency(&spools, choices.currency.as_deref())?,
    };
    let mut tags = Tags(yours.tags.keys().cloned().collect());
    let new = spools
        .iter()
        .map(|spool| decided.spool(spool, &mut tags))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(prune::referenced(Commit {
        skipped: preview.file.spools - new.len(),
        spools: new,
        places: decided.places.new,
        reusable_spools: decided.holders.new,
    }))
}

/// The words a refusal shows.
fn refused(words: impl Into<String>) -> Error {
    Error::Refused(words.into())
}

/// Whether the file marks the spool used up, or says it has nothing left.
pub(crate) fn finished(spool: &ImportedSpool) -> bool {
    spool.used_up
        || spool
            .remaining_grams
            .is_some_and(|left| left <= Decimal::ZERO)
}

/// The spools to add: not already here, not unticked, and not used up when the person leaves
/// used-up spools out. Refuses an unticked spool that is not a likely duplicate.
fn kept(
    spools: &[ImportedSpool],
    preview: &Preview,
    choices: &Choices,
) -> Result<Vec<ImportedSpool>, Error> {
    check_skip(&choices.skip, preview)?;
    let unwanted = unwanted_filaments(preview, choices);
    let here: HashSet<&str> = preview
        .already_here
        .iter()
        .map(|here| here.source_id.as_str())
        .collect();
    Ok(spools
        .iter()
        .filter(|spool| {
            !left_out(spool, &here, choices) && !unwanted.contains(spool.source_id.as_str())
        })
        .cloned()
        .collect())
}

/// The ids in the file of spools whose filament the person chose not to import.
fn unwanted_filaments<'a>(preview: &'a Preview, choices: &Choices) -> HashSet<&'a str> {
    preview
        .filaments
        .iter()
        .filter(|filament| {
            matches!(
                choices.filaments.get(&filament.key),
                Some(FilamentChoice::Skip { .. })
            )
        })
        .flat_map(|filament| filament.source_ids.iter().map(String::as_str))
        .collect()
}

/// Refuses to leave out a spool that is not a likely duplicate.
fn check_skip(skip: &[String], preview: &Preview) -> Result<(), Error> {
    let duplicate = |id: &str| {
        preview
            .likely_duplicates
            .iter()
            .any(|duplicate| duplicate.source_id == id)
    };
    known(skip.iter(), duplicate, |id| {
        format!("Spool {id} is not a likely duplicate, so it is not left out.")
    })
}

/// Refuses the first of `keys` that `knows` does not know, in the `words` for it.
fn known<'a>(
    mut keys: impl Iterator<Item = &'a String>,
    knows: impl Fn(&str) -> bool,
    words: impl Fn(&str) -> String,
) -> Result<(), Error> {
    match keys.find(|key| !knows(key)) {
        Some(key) => Err(refused(words(key))),
        None => Ok(()),
    }
}

fn left_out(spool: &ImportedSpool, here: &HashSet<&str>, choices: &Choices) -> bool {
    let unwanted = finished(spool) && !choices.used_up;
    here.contains(spool.source_id.as_str()) || choices.skip.contains(&spool.source_id) || unwanted
}

/// The currency of prices the file gives without one: the person's, which must be a
/// three-letter code, and which is needed when any spool added has such a price.
fn currency(spools: &[ImportedSpool], chosen: Option<&str>) -> Result<Option<String>, Error> {
    match chosen {
        Some(code) => crate::spool::price(Some(Decimal::ZERO), Some(code.trim().to_string()))
            .map(|price| price.map(|price| price.currency))
            .map_err(|refusal| refused(refusal.message())),
        None => no_currency(spools),
    }
}

/// No currency, when no spool added has a price without one.
fn no_currency(spools: &[ImportedSpool]) -> Result<Option<String>, Error> {
    let needed = spools
        .iter()
        .any(|spool| spool.price.is_some() && spool.currency.is_none());
    if needed {
        return Err(refused(
            "Choose the currency of the prices the file gives without one.",
        ));
    }
    Ok(None)
}

/// The NFC tags linked to a spool, by [`tag_key`], and those the import has given out.
struct Tags(HashSet<String>);

impl Tags {
    /// The UIDs in `uids` no spool has yet, which are then taken.
    fn take<'a>(&mut self, uids: impl Iterator<Item = &'a String>) -> Vec<String> {
        uids.filter(|uid| self.0.insert(tag_key(uid)))
            .cloned()
            .collect()
    }
}
