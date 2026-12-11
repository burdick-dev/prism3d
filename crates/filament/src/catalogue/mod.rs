//! The filament catalogue: every filament in the Open Filament Database snapshot, gathered with
//! its brand, colours, print settings, sizes and store links, ready to search.

mod build;
pub mod colour;
mod query;
pub mod snapshot;

use std::collections::BTreeSet;
use std::collections::HashMap;

use serde::Serialize;

pub use colour::Family;
pub use query::Card;
pub use query::Facet;
pub use query::Overview;
pub use query::Page;
pub use query::Query;

/// The catalogue the service answers from. It never changes while the service runs.
#[derive(Debug, Default)]
pub struct Catalogue {
    /// The snapshot's version, such as `2026.12.10`. `None` when there is no snapshot.
    version: Option<String>,
    /// The credit the Open Filament Database asks for, as the snapshot states it.
    attribution: Option<String>,
    /// Ordered by brand, then name.
    filaments: Vec<Filament>,
    by_id: HashMap<String, usize>,
    /// A colour's id to its filament's place and its own place among that filament's colours.
    by_colour: HashMap<String, (usize, usize)>,
}

/// How many spools a person has of each colour, by the colour's id. Archived spools do not count.
pub type Owned = HashMap<String, usize>;

impl Catalogue {
    /// Reads a snapshot as published (`all.json`).
    pub fn from_json(bytes: &[u8]) -> Result<Self, serde_json::Error> {
        let snapshot: snapshot::Snapshot = serde_json::from_slice(bytes)?;
        Ok(build::catalogue(snapshot))
    }

    pub fn filament(&self, id: &str) -> Option<&Filament> {
        self.by_id.get(id).map(|&at| &self.filaments[at])
    }

    /// A colour and the filament it is a colour of.
    pub fn colour(&self, id: &str) -> Option<(&Filament, &Colour)> {
        self.by_colour.get(id).map(|&(filament, colour)| {
            let filament = &self.filaments[filament];
            (filament, &filament.colours[colour])
        })
    }

    /// The credit to show wherever catalogue data is shown.
    pub fn attribution(&self) -> Option<&str> {
        self.attribution.as_deref()
    }

    pub fn is_empty(&self) -> bool {
        self.filaments.is_empty()
    }
}

/// One filament with everything the filament page shows.
#[derive(Debug, Serialize)]
pub struct Filament {
    pub id: String,
    pub brand: Brand,
    pub name: String,
    pub material: String,
    /// Millimetres, from its sizes, smallest first.
    pub diameters: Vec<f64>,
    /// g/cm³.
    pub density: Option<f64>,
    pub nozzle: Option<Temperatures>,
    pub bed: Option<Temperatures>,
    pub drying: Option<Drying>,
    pub data_sheet_url: Option<String>,
    pub discontinued: bool,
    pub colours: Vec<Colour>,
    /// How the filament is sold, across its colours. Each colour has its own store links.
    pub sizes: Vec<SizeSummary>,
    #[serde(skip)]
    search: Search,
}

#[derive(Debug, Clone, Serialize)]
pub struct Brand {
    pub id: String,
    pub name: String,
}

/// °C. Either end can be missing from the dataset.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Temperatures {
    pub min: Option<f64>,
    pub max: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Drying {
    /// °C.
    pub temperature: Option<f64>,
    pub hours: Option<f64>,
}

#[derive(Debug, Serialize)]
pub struct Colour {
    pub id: String,
    pub name: String,
    pub hex: Option<String>,
    /// Every hex of a multicolour filament; empty for a single colour.
    pub hexes: Vec<String>,
    /// HueForge's transmission distance.
    pub transmission_distance: Option<f64>,
    /// The traits set on this colour, such as `silk`, in the dataset's own words.
    pub traits: Vec<String>,
    pub discontinued: bool,
    /// How this colour is sold, and where.
    pub sizes: Vec<Size>,
}

/// A way a colour is sold.
#[derive(Debug, PartialEq, Serialize)]
pub struct Size {
    /// Grams of filament.
    pub weight: f64,
    /// Millimetres.
    pub diameter: f64,
    /// Sold without a spool.
    pub refill: bool,
    /// Grams, when the dataset knows it.
    pub empty_spool_weight: Option<f64>,
    /// The GTIN on the packaging, when the dataset knows it.
    pub barcode: Option<String>,
    /// One link per store, in the order the dataset lists them.
    pub stores: Vec<StoreLink>,
}

/// A way the filament is sold in any of its colours.
#[derive(Debug, PartialEq, Serialize)]
pub struct SizeSummary {
    /// Grams of filament.
    pub weight: f64,
    /// Millimetres.
    pub diameter: f64,
    pub refill: bool,
    /// Grams, when the dataset knows it for any colour.
    pub empty_spool_weight: Option<f64>,
    /// The names of the stores that sell it in some colour.
    pub stores: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct StoreLink {
    pub store: String,
    pub url: String,
}

/// What a filter or search compares against, worked out once when the catalogue is built.
#[derive(Debug, Default)]
struct Search {
    /// Brand, name, material and colour names, in lower case.
    text: String,
    families: BTreeSet<Family>,
    traits: BTreeSet<String>,
}
