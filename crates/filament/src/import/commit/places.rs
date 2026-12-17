//! Step 3's places, chosen: where each location's spools go. A new place is a shelf of one
//! column and one row, as Places adds one by default (ADR 0019). Spools are put only on your
//! shelves, cabinets and dryers: never into a printer, an AMS or onto an external holder.

use std::collections::BTreeMap;

use super::Choices;
use super::PlaceChoice;
use super::PrinterChoice;
use super::Target;
use super::known;
use super::refused;
use crate::catalog::Error;
use crate::import::ImportedSpool;
use crate::import::plan::Location;
use crate::import::plan::Placing;
use crate::import::plan::Preview;
use crate::import::plan::Yours;
use crate::import::plan::squashed;
use crate::place::check_name;

/// Where each location's spools go, and the places to add.
#[derive(Debug, Default)]
pub(super) struct Places {
    /// By the location's text as places are compared.
    by_location: BTreeMap<String, Option<Target>>,
    pub new: Vec<String>,
}

impl Places {
    /// Where `spool` goes; `None` for not placed.
    pub fn of(&self, spool: &ImportedSpool) -> Option<Target> {
        let location = squashed(spool.location.as_deref());
        self.by_location.get(&location).copied().flatten()
    }
}

/// Refuses a choice for a location the file does not name, and a place that is not one of your
/// shelves, cabinets or dryers.
pub(super) fn chosen(preview: &Preview, choices: &Choices, yours: &Yours) -> Result<Places, Error> {
    let locations = &preview.places.locations;
    let named = |text: &str| locations.iter().any(|location| location.text == text);
    known(choices.places.keys(), named, |text| {
        format!("The file names no place {text}.")
    })?;
    let printer = printer(preview, choices.on_printer.as_ref(), yours)?;
    let mut places = Places::default();
    for location in locations {
        let choice = choices.places.get(&location.text);
        let target = places.target(location, choice, yours, printer)?;
        places
            .by_location
            .insert(squashed(Some(&location.text)), target);
    }
    Ok(places)
}

impl Places {
    /// Where the location's spools go: as chosen, else as the preview has it.
    fn target(
        &mut self,
        location: &Location,
        choice: Option<&PlaceChoice>,
        yours: &Yours,
        printer: Option<Target>,
    ) -> Result<Option<Target>, Error> {
        match choice {
            Some(choice) => self.choose(location, choice, yours),
            None => Ok(preset(&location.placing, printer)),
        }
    }

    fn choose(
        &mut self,
        location: &Location,
        choice: &PlaceChoice,
        yours: &Yours,
    ) -> Result<Option<Target>, Error> {
        match choice {
            PlaceChoice::Yours { place } => storage(yours, place).map(Some),
            PlaceChoice::Create { name, .. } => self.create(name.as_deref(), location).map(Some),
            PlaceChoice::NotPlaced { .. } => Ok(None),
        }
    }

    /// A new shelf named `name`, or as the file names the location. Locations given the same
    /// name share one.
    fn create(&mut self, name: Option<&str>, location: &Location) -> Result<Target, Error> {
        let name = check_name(name.unwrap_or(&location.text)).map_err(refused)?;
        let same = |known: &String| squashed(Some(known)) == squashed(Some(&name));
        let at = self.new.iter().position(same).unwrap_or(self.new.len());
        if at == self.new.len() {
            self.new.push(name);
        }
        Ok(Target::New(at))
    }
}

/// Where spools of locations on a printer go: the person's choice, else the preview's.
fn printer(
    preview: &Preview,
    choice: Option<&PrinterChoice>,
    yours: &Yours,
) -> Result<Option<Target>, Error> {
    let preset = preview.places.printer_destination.as_ref();
    match choice {
        Some(PrinterChoice::Yours { place }) => storage(yours, place).map(Some),
        Some(PrinterChoice::NotPlaced { .. }) => Ok(None),
        None => Ok(preset.map(|place| Target::Yours(place.id))),
    }
}

/// A location the person left as the preview has it: yours goes there, a printer's goes with
/// the printer's spools, and any other comes in not placed.
fn preset(placing: &Placing, printer: Option<Target>) -> Option<Target> {
    match placing {
        Placing::Yours { place } => Some(Target::Yours(place.id)),
        Placing::OnPrinter => printer,
        Placing::Close { .. } | Placing::New => None,
    }
}

/// The place with `code`, in any case, when it is one of your shelves, cabinets or dryers.
fn storage(yours: &Yours, code: &str) -> Result<Target, Error> {
    yours
        .places
        .iter()
        .find(|place| place.code.eq_ignore_ascii_case(code.trim()))
        .filter(|place| matches!(place.kind.as_str(), "shelf" | "cabinet" | "dryer"))
        .map(|place| Target::Yours(place.id))
        .ok_or_else(|| {
            refused("Spools go on one of your shelves, cabinets or dryers, not into a printer.")
        })
}
