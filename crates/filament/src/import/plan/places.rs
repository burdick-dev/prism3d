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
    pub id: Uuid,
    pub name: String,
    pub kind: String,
}

impl From<&YourPlace> for PlaceRef {
    fn from(place: &YourPlace) -> Self {
        Self {
            id: place.id,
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
    if let Some(place) = yours
        .places
        .iter()
        .find(|place| storage(place) && squashed(Some(&place.name)) == key)
    {
        return Placing::Yours {
            place: place.into(),
        };
    }
    let named = words(text);
    if on_printer(&key, &named, yours) {
        return Placing::OnPrinter;
    }
    let close: Vec<PlaceRef> = yours
        .places
        .iter()
        .filter(|place| storage(place) && close(&named, &words(&place.name)))
        .map(PlaceRef::from)
        .collect();
    if close.is_empty() {
        Placing::New
    } else {
        Placing::Close { places: close }
    }
}

fn on_printer(key: &str, named: &Words, yours: &Yours) -> bool {
    let holder = yours.places.iter().any(|place| {
        matches!(place.kind.as_str(), "ams" | "external") && squashed(Some(&place.name)) == key
    });
    let printer = yours.printers.iter().any(|name| {
        let printer = words(name);
        !printer.is_empty() && printer.is_subset(named)
    });
    holder || printer || named.contains("ams")
}

fn close(a: &Words, b: &Words) -> bool {
    if a.is_empty() || b.is_empty() {
        return false;
    }
    a.is_subset(b) || b.is_subset(a) || (a.len() == b.len() && covers(a, b) && covers(b, a))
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
