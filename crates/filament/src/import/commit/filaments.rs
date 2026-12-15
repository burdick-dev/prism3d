//! Step 2's filaments, chosen: what each spool is, a catalog color or a custom spool.

use std::collections::BTreeMap;
use std::collections::HashMap;

use super::FilamentChoice;
use super::known;
use super::refused;
use crate::catalog::Catalog;
use crate::catalog::Error;
use crate::import::plan::Filament;
use crate::import::plan::Match;
use crate::import::plan::Preview;

/// What a spool is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Of {
    /// The catalog color with this id.
    Color(String),
    /// A custom spool, starting from this catalog filament or from nothing.
    Custom(Option<String>),
}

/// What each spool is, by its id in the file; a filament not imported has none. Refuses a choice for a filament the preview does
/// not have, and a color the catalog does not have.
pub(super) fn chosen(
    preview: &Preview,
    chosen: &BTreeMap<String, FilamentChoice>,
    catalog: &Catalog,
) -> Result<HashMap<String, Of>, Error> {
    let has = |key: &str| preview.filaments.iter().any(|filament| filament.key == key);
    known(chosen.keys(), has, |key| {
        format!("The file has no filament {key}.")
    })?;
    let mut of = HashMap::new();
    for filament in &preview.filaments {
        let choice = chosen.get(&filament.key);
        if matches!(choice, Some(FilamentChoice::Skip { .. })) {
            continue;
        }
        let made = made(filament, choice, catalog)?;
        for source_id in &filament.source_ids {
            of.insert(source_id.clone(), made.clone());
        }
    }
    Ok(of)
}

fn made(
    filament: &Filament,
    choice: Option<&FilamentChoice>,
    catalog: &Catalog,
) -> Result<Of, Error> {
    match choice {
        Some(FilamentChoice::Color { color_id }) => color(catalog, color_id),
        Some(FilamentChoice::Custom { .. } | FilamentChoice::Skip { .. }) => {
            Ok(custom(&filament.found))
        }
        None => Ok(preset(&filament.found)),
    }
}

/// The catalog's own id for the color `id` names, which may be one of its aliases.
fn color(catalog: &Catalog, id: &str) -> Result<Of, Error> {
    let found = catalog.color(id)?;
    found
        .map(|(_, color)| Of::Color(color.id))
        .ok_or_else(|| refused(format!("The catalog has no color {id}.")))
}

/// The match, else a custom spool.
fn preset(found: &Match) -> Of {
    match found {
        Match::Matched { color, .. } => Of::Color(color.id.clone()),
        other => custom(other),
    }
}

/// A custom spool, from the catalog filament when the preview found only that.
fn custom(found: &Match) -> Of {
    match found {
        Match::FilamentOnly { filament_id } => Of::Custom(Some(filament_id.clone())),
        _ => Of::Custom(None),
    }
}
