//! Step 3, Places: each location the file names, and where its spools go.
//!
//! A location is, checked in this order:
//! - **yours** when its name is one of your shelves', cabinets' or dryers', with case and spaces
//!   ignored;
//! - **on a printer** when it names one: it is an AMS's or external holder's name, case and
//!   spaces ignored, has every word of a printer's name, or has the word "AMS". The import never
//!   puts a spool into a printer, so these spools go to one destination, preset to the shelf or
//!   cabinet holding the most of your spools (the first in your order on a tie; none when no shelf
//!   or cabinet holds any), or come in not placed;
//! - **close** to your shelves, cabinets and dryers whose words, compared as the catalog matcher
//!   compares them (case, punctuation and grey/gray ignored), are the same in another order, hold
//!   the location's or are held by them, or differ only by one-letter near misses ("Rakc A" for
//!   "Rack A");
//! - **new** otherwise: a place to create.

use serde::Serialize;
use uuid::Uuid;

use super::YourPlace;
use super::Yours;
use super::filaments::squashed;
use crate::catalog::matching::Words;
use crate::catalog::matching::words;
use crate::catalog::suggest::covers;
use crate::import::ImportedSpool;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Places {
    /// Each location, in the order the file first names it.
    pub locations: Vec<Location>,
    /// Where the spools of locations on a printer are preset to go.
    pub printer_destination: Option<PlaceRef>,
    /// Spools with no location: they come in not placed.
    pub not_placed: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Location {
    /// As the file first writes it.
    pub text: String,
    pub spools: usize,
    #[serde(flatten)]
    pub placing: Placing,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Placing {
    Yours { place: PlaceRef },
    Close { places: Vec<PlaceRef> },
    New,
    OnPrinter,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PlaceRef {
    /// Only the import reads it; the person's choices name the place by `code`.
    #[serde(skip)]
    pub id: Uuid,
    pub code: String,
    pub name: String,
    pub kind: String,
}

impl From<&YourPlace> for PlaceRef {
    fn from(place: &YourPlace) -> Self {
        Self {
            id: place.id,
            code: place.code.clone(),
            name: place.name.clone(),
            kind: place.kind.clone(),
        }
    }
}

fn storage(place: &YourPlace) -> bool {
    matches!(place.kind.as_str(), "shelf" | "cabinet" | "dryer")
}

pub(super) fn places(spools: &[&ImportedSpool], yours: &Yours) -> Places {
    let mut locations: Vec<Location> = Vec::new();
    for text in spools.iter().filter_map(|spool| spool.location.as_deref()) {
        match locations
            .iter_mut()
            .find(|known| squashed(Some(&known.text)) == squashed(Some(text)))
        {
            Some(known) => known.spools += 1,
            None => locations.push(Location {
                text: text.to_string(),
                spools: 1,
                placing: placing(text, yours),
            }),
        }
    }
    Places {
        locations,
        printer_destination: destination(&yours.places),
        not_placed: spools
            .iter()
            .filter(|spool| spool.location.is_none())
            .count(),
    }
}

fn placing(text: &str, yours: &Yours) -> Placing {
    let key = squashed(Some(text));
    let named = words(text);
    yours_named(&key, yours)
        .or_else(|| on_printer(&key, &named, yours).then_some(Placing::OnPrinter))
        .unwrap_or_else(|| close_or_new(&named, yours))
}

/// Your shelf, cabinet or dryer of that name, case and spaces ignored.
fn yours_named(key: &str, yours: &Yours) -> Option<Placing> {
    let place = yours.places.iter().find(|place| same_storage(place, key))?;
    Some(Placing::Yours {
        place: place.into(),
    })
}

fn same_storage(place: &YourPlace, key: &str) -> bool {
    storage(place) && squashed(Some(&place.name)) == key
}

fn close_or_new(named: &Words, yours: &Yours) -> Placing {
    let close: Vec<PlaceRef> = yours
        .places
        .iter()
        .filter(|place| close_storage(place, named))
        .map(PlaceRef::from)
        .collect();
    if close.is_empty() {
        Placing::New
    } else {
        Placing::Close { places: close }
    }
}

fn close_storage(place: &YourPlace, named: &Words) -> bool {
    storage(place) && close(named, &words(&place.name))
}

fn on_printer(key: &str, named: &Words, yours: &Yours) -> bool {
    let holder = yours.places.iter().any(|place| holder_named(place, key));
    let printer = yours.printers.iter().any(|name| names_printer(named, name));
    holder || printer || named.contains("ams")
}

/// Whether `place` is an AMS or external holder of that name, case and spaces ignored.
fn holder_named(place: &YourPlace, key: &str) -> bool {
    matches!(place.kind.as_str(), "ams" | "external") && squashed(Some(&place.name)) == key
}

/// Whether the location's words hold every word of the printer's name.
fn names_printer(named: &Words, printer: &str) -> bool {
    let printer = words(printer);
    !printer.is_empty() && printer.is_subset(named)
}

fn close(a: &Words, b: &Words) -> bool {
    both_named(a, b) && (held(a, b) || near(a, b))
}

fn both_named(a: &Words, b: &Words) -> bool {
    !a.is_empty() && !b.is_empty()
}

/// One holds the other: the same words in any order, or some left out.
fn held(a: &Words, b: &Words) -> bool {
    a.is_subset(b) || b.is_subset(a)
}

/// As many words, each the other's or a near miss of it.
fn near(a: &Words, b: &Words) -> bool {
    a.len() == b.len() && covers(a, b) && covers(b, a)
}

/// The shelf or cabinet holding the most of your spools, the first in your order on a tie.
fn destination(places: &[YourPlace]) -> Option<PlaceRef> {
    let mut best: Option<&YourPlace> = None;
    for place in places
        .iter()
        .filter(|place| matches!(place.kind.as_str(), "shelf" | "cabinet") && place.spools > 0)
    {
        if best.is_none_or(|best| place.spools > best.spools) {
            best = Some(place);
        }
    }
    best.map(PlaceRef::from)
}
