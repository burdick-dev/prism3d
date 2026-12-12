//! The filament catalog: the Open Filament Database, filled in and added to from OpenPrintTag and
//! FilamentColors.xyz, with makers' own data sheets winning every value they have (ADR 0016). Each
//! filament is gathered with its brand, colors, print settings, sizes and store links, ready to
//! search, and each value names its source.

mod build;
pub mod color;
mod datasheets;
pub mod filamentcolors;
mod matching;
mod merge;
mod ofdb;
mod offers;
pub mod openprinttag;
mod query;
mod slot;
pub mod snapshot;
mod source;

use std::collections::BTreeSet;
use std::collections::HashMap;

use serde::Serialize;

pub use color::Family;
pub use query::Card;
pub use query::Facet;
pub use query::Overview;
pub use query::Page;
pub use query::Query;
pub use source::Source;
pub use source::Sources;

/// The catalog the service answers from. It never changes while the service runs.
#[derive(Debug, Default)]
pub struct Catalog {
    /// The snapshot's version, such as `2026.12.10`. `None` when there is no snapshot.
    version: Option<String>,
    /// The credit for every source the catalog holds data from.
    attribution: Option<String>,
    /// Ordered by brand, then name.
    filaments: Vec<Filament>,
    by_id: HashMap<String, usize>,
    /// A color's id to its filament's place and its own place among that filament's colors.
    by_color: HashMap<String, (usize, usize)>,
    /// The filaments a data sheet record names that the catalog does not have.
    strays: Vec<String>,
}

/// How many spools a person has of each color, by the color's id. Archived spools do not count.
pub type Owned = HashMap<String, usize>;

/// The catalogs, as the image carries them. Only the Open Filament Database is required.
#[derive(Debug, Default)]
pub struct Inputs<'a> {
    /// The Open Filament Database snapshot as published (`all.json`).
    pub ofdb: &'a [u8],
    pub openprinttag: Option<&'a [u8]>,
    pub filamentcolors: Option<&'a [u8]>,
    /// Makers' data sheets as burdick-dev/filament-datasheets publishes them (`datasheets.json`).
    pub datasheets: Option<&'a [u8]>,
}

/// A catalog that could not be read, and which one.
#[derive(Debug)]
pub struct Unreadable {
    pub source: Source,
    pub error: serde_json::Error,
}

impl std::fmt::Display for Unreadable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.source.credit(), self.error)
    }
}

impl std::error::Error for Unreadable {}

impl Catalog {
    /// Reads an Open Filament Database snapshot as published (`all.json`), with nothing merged in.
    pub fn from_json(bytes: &[u8]) -> Result<Self, serde_json::Error> {
        Self::from_inputs(&Inputs {
            ofdb: bytes,
            ..Inputs::default()
        })
        .map_err(|unreadable| unreadable.error)
    }

    /// Reads every catalog given and merges them (ADR 0016).
    pub fn from_inputs(inputs: &Inputs) -> Result<Self, Unreadable> {
        fn read<T: serde::de::DeserializeOwned>(
            source: Source,
            bytes: &[u8],
        ) -> Result<T, Unreadable> {
            serde_json::from_slice(bytes).map_err(|error| Unreadable { source, error })
        }
        let snapshot: snapshot::Snapshot = read(Source::OpenFilamentDatabase, inputs.ofdb)?;
        let mut parts = merge::Parts::default();
        if let Some(bytes) = inputs.openprinttag {
            parts.openprinttag = Some(read(Source::OpenPrintTag, bytes)?);
        }
        if let Some(bytes) = inputs.filamentcolors {
            parts.filamentcolors = Some(read(Source::FilamentColors, bytes)?);
        }
        let sheets = match inputs.datasheets {
            Some(bytes) => Some(read(Source::MakerDataSheet, bytes)?),
            None => None,
        };
        Ok(build::catalog(snapshot, parts, sheets))
    }

    pub fn filament(&self, id: &str) -> Option<&Filament> {
        self.by_id.get(id).map(|&at| &self.filaments[at])
    }

    /// A color and the filament it is a color of.
    pub fn color(&self, id: &str) -> Option<(&Filament, &Color)> {
        self.by_color.get(id).map(|&(filament, color)| {
            let filament = &self.filaments[filament];
            (filament, &filament.colors[color])
        })
    }

    /// The credit to show wherever catalog data is shown.
    pub fn attribution(&self) -> Option<&str> {
        self.attribution.as_deref()
    }

    pub fn is_empty(&self) -> bool {
        self.filaments.is_empty()
    }

    /// The filaments a data sheet record names that the catalog does not have. Their records are
    /// left out; the service warns about them, so a record that lost its filament is noticed.
    pub fn strays(&self) -> &[String] {
        &self.strays
    }
}

/// One filament with everything the filament page shows.
#[derive(Debug, Serialize)]
pub struct Filament {
    pub id: String,
    /// The catalog that lists this filament. The Open Filament Database unless only another
    /// catalog has it.
    pub origin: Source,
    pub brand: Brand,
    pub name: String,
    pub material: String,
    /// Millimeters, from its sizes, smallest first.
    pub diameters: Vec<f64>,
    /// Millimeters, plus or minus.
    pub diameter_tolerance: Option<f64>,
    /// g/cm³.
    pub density: Option<f64>,
    pub nozzle: Option<Temperatures>,
    pub bed: Option<Temperatures>,
    pub chamber: Option<Temperatures>,
    pub drying: Option<Drying>,
    /// Part-cooling fan, percent.
    pub fan: Option<Range>,
    /// The highest volumetric flow, mm³/s.
    pub max_flow: Option<f64>,
    /// mm/s.
    pub print_speed: Option<Range>,
    /// `required`, `recommended` or `not_needed`.
    pub enclosure: Option<String>,
    /// The smallest nozzle, millimeters.
    pub min_nozzle: Option<f64>,
    pub shore_hardness: Option<Hardness>,
    pub data_sheet_url: Option<String>,
    pub safety_sheet_url: Option<String>,
    /// Test results from the maker's data sheet, each with the catalog it came from.
    pub datasheet: Vec<Measurement>,
    pub discontinued: bool,
    /// Where each value above came from, by its field name.
    pub sources: Sources,
    pub colors: Vec<Color>,
    /// How the filament is sold, across its colors. Each color has its own store links.
    pub sizes: Vec<SizeSummary>,
    #[serde(skip)]
    search: Search,
}

#[derive(Debug, Clone, Serialize)]
pub struct Brand {
    pub id: String,
    pub name: String,
}

/// The lowest and highest of a setting. Either end can be missing.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Range {
    pub min: Option<f64>,
    pub max: Option<f64>,
}

impl Range {
    /// `None` when neither end is known.
    pub fn of(min: Option<f64>, max: Option<f64>) -> Option<Self> {
        (min.is_some() || max.is_some()).then_some(Self { min, max })
    }
}

/// °C.
pub type Temperatures = Range;

/// Shore hardness, on the A scale for soft filaments and the D scale for harder ones.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Hardness {
    /// `A` or `D`.
    pub scale: char,
    pub value: f64,
}

impl Hardness {
    pub fn of(a: Option<f64>, d: Option<f64>) -> Option<Self> {
        a.map(|value| Self { scale: 'A', value })
            .or(d.map(|value| Self { scale: 'D', value }))
    }
}

/// One result from a data sheet, such as tensile strength along X-Y.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Measurement {
    /// Such as `tensile_strength` or `vicat_softening`.
    pub property: String,
    /// `XY`, `Z`, or `None` when the sheet does not say.
    pub direction: Option<String>,
    pub value: f64,
    pub plus_minus: Option<f64>,
    pub unit: String,
    /// The test standard, such as `ISO 527`.
    pub standard: Option<String>,
    /// The catalog this result came from. A filament's results can come from more than one: each
    /// property and direction is taken from the catalog that wins it.
    pub source: Source,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Drying {
    /// °C.
    pub temperature: Option<f64>,
    pub hours: Option<f64>,
}

#[derive(Debug, Serialize)]
pub struct Color {
    pub id: String,
    /// The catalog that lists this color. The Open Filament Database unless only another catalog
    /// has it.
    pub origin: Source,
    pub name: String,
    /// `#RRGGBB`, as the catalog states it.
    pub hex: Option<String>,
    /// Every hex of a multicolor filament; empty for a single color.
    pub hexes: Vec<String>,
    /// HueForge's transmission distance, as the catalog states it.
    pub transmission_distance: Option<f64>,
    /// CIE L*a*b*.
    pub lab: Option<[f64; 3]>,
    /// A RAL code, such as `RAL 5012`.
    pub ral: Option<String>,
    /// A Pantone code, such as `2985 C`.
    pub pantone: Option<String>,
    /// The traits set on this color, such as `silk`, in the catalog's own words.
    pub traits: Vec<String>,
    /// A printed swatch of this color, measured and photographed at FilamentColors.xyz.
    pub measured: Option<Measured>,
    pub discontinued: bool,
    /// How this color is sold, and where.
    pub sizes: Vec<Size>,
    /// Where each value above came from, by its field name.
    pub sources: Sources,
    /// The ids other catalogs give this color. A spool saved with one of them while that catalog
    /// alone had the color still finds it once a catalog that wins has it too (ADR 0016).
    #[serde(skip)]
    aliases: Vec<String>,
}

/// A FilamentColors.xyz swatch. Its photos are linked, not copied (ADR 0016).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Measured {
    /// `#RRGGBB`.
    pub hex: Option<String>,
    pub transmission_distance: Option<f64>,
    pub front_photo: Option<String>,
    pub back_photo: Option<String>,
    /// The swatch's page.
    pub url: String,
}

/// A way a color is sold.
#[derive(Debug, PartialEq, Serialize)]
pub struct Size {
    /// Grams of filament.
    pub weight: f64,
    /// Millimeters.
    pub diameter: f64,
    /// Sold without a spool.
    pub refill: bool,
    /// Grams, when a catalog knows it.
    pub empty_spool_weight: Option<f64>,
    /// The GTIN on the packaging, when a catalog knows it.
    pub barcode: Option<String>,
    /// The maker's own number for this size.
    pub sku: Option<String>,
    pub spool: Option<Spool>,
    /// One link per store, in the order the dataset lists them.
    pub stores: Vec<StoreLink>,
    /// Where each value above came from, by its field name.
    pub sources: Sources,
}

/// The empty spool's size, millimeters.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Spool {
    pub outer_diameter: f64,
    pub width: f64,
    pub hole_diameter: f64,
}

/// A way the filament is sold in any of its colors.
#[derive(Debug, PartialEq, Serialize)]
pub struct SizeSummary {
    /// Grams of filament.
    pub weight: f64,
    /// Millimeters.
    pub diameter: f64,
    pub refill: bool,
    /// Grams, when a catalog knows it for any color.
    pub empty_spool_weight: Option<f64>,
    pub spool: Option<Spool>,
    /// The names of the stores that sell it in some color.
    pub stores: Vec<String>,
    /// Where each value above came from, by its field name.
    pub sources: Sources,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct StoreLink {
    pub store: String,
    pub url: String,
}

/// What a filter or search compares against, worked out once when the catalog is built.
#[derive(Debug, Default)]
struct Search {
    /// Brand, name, material and color names, in lower case.
    text: String,
    families: BTreeSet<Family>,
    traits: BTreeSet<String>,
}
