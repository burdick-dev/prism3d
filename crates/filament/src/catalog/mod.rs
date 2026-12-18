//! The filament catalog Prism3D reads: the one burdick-dev/prism3d-filament-catalog builds and
//! publishes, bundled into the image as `catalog.sqlite.gz` with its `manifest.json` (ADR 0018). It
//! is checked and loaded into an in-memory SQLite database once, and every question is answered
//! from it with SQL. Prism3D never writes to it. Each value names the source it came from
//! (ADR 0016).

mod checks;
mod choices;
pub mod color;
mod entry;
mod filament_type;
pub(crate) mod matching;
mod material;
mod query;
mod read;
mod slot;
mod source;
mod store;
pub(crate) mod suggest;

use std::collections::HashMap;
use std::sync::Mutex;

use rusqlite::Connection;
use serde::Deserialize;
use serde::Serialize;

pub use choices::ColorChoice;
pub use color::Family;
pub use entry::ColorEntry;
pub use entry::Entry;
pub use entry::FilamentEntry;
pub use filament_type::FilamentType;
pub use filament_type::TypeName;
pub use filament_type::TypeSource;
pub use filament_type::TypeValue;
pub use matching::CLOSE;
pub use matching::distance;
pub use material::is_support;
pub use material::material_name;
pub use query::Card;
pub use query::Facet;
pub use query::MAX_QUERY;
pub use query::MAX_WORDS;
pub use query::Overview;
pub use query::Page;
pub use query::Query;
pub use source::Source;
pub use source::Sources;
pub use store::CATALOG;
pub use store::MANIFEST;
pub use store::SCHEMA;
pub use store::Unreadable;
pub use suggest::Named;
pub use suggest::Ranked;

/// A catalog question that could not be answered.
#[derive(Debug)]
pub enum Error {
    /// The question asks more than the catalog answers, such as a search with too many words. The
    /// words are for the person who asked.
    Refused(String),
    /// The catalog could not answer. Its rows were checked when it was opened, so this is a fault
    /// to log, not something the person did.
    Failed(rusqlite::Error),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Refused(message) => f.write_str(message),
            Self::Failed(error) => write!(f, "filament catalog query failed: {error}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<rusqlite::Error> for Error {
    fn from(error: rusqlite::Error) -> Self {
        Self::Failed(error)
    }
}

/// The catalog the service answers from. It never changes while the service runs.
#[derive(Debug)]
pub struct Catalog {
    /// The catalog's version, such as `2026.12.12.1`, from its `manifest.json`. `None` when there
    /// is no catalog.
    version: Option<String>,
    /// The credit for every source the catalog holds data from. `None` when it has none.
    attribution: Option<String>,
    /// The catalog, in memory and read-only.
    db: Mutex<Connection>,
}

/// How many spools a person has of each color, by the color's id. Archived spools do not count.
pub type Owned = HashMap<String, usize>;

impl Default for Catalog {
    /// An empty catalog: the published tables with no rows.
    fn default() -> Self {
        Self::empty()
    }
}

impl Catalog {
    /// The credit to show wherever catalog data is shown.
    pub fn attribution(&self) -> Option<&str> {
        self.attribution.as_deref()
    }

    pub fn version(&self) -> Option<&str> {
        self.version.as_deref()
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
    /// The type the catalog places it in, such as PLA-CF, with the type's defaults and usual
    /// ranges. `None` when the catalog gives it none.
    #[serde(rename = "type")]
    pub filament_type: Option<FilamentType>,
    /// What the maker's sheet says it is made of, when it says: a support for ABS (material
    /// ABS-S) is made of HIPS.
    pub made_of: Option<String>,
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
    /// Values a maker's sheet or store page states that the catalog held back, in the order the
    /// catalog lists them (#222).
    pub errata: Vec<Erratum>,
    pub discontinued: bool,
    /// Where each value above came from, by its field name.
    pub sources: Sources,
    pub colors: Vec<Color>,
    /// How the filament is sold, across its colors. Each color has its own store links.
    pub sizes: Vec<SizeSummary>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Brand {
    pub id: String,
    pub name: String,
}

/// The lowest and highest of a setting. Either end can be missing.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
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
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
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

/// A value a maker's sheet or store page states, but the catalog held back, with why.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Erratum {
    /// The catalog that read the value.
    pub source: Source,
    /// The sheet or page that states it.
    pub url: String,
    /// Such as `tensile_modulus`, or a print setting such as `bed`. `None` for a statement the
    /// catalog could not place.
    pub property: Option<String>,
    /// `XY`, `Z`, or `None`.
    pub direction: Option<String>,
    pub value: Option<f64>,
    pub plus_minus: Option<f64>,
    pub unit: Option<String>,
    /// The sheet's own words, when the catalog kept them.
    pub quote: Option<String>,
    /// Why it was held back, in the catalog's words.
    pub reason: String,
    pub kind: ErratumKind,
}

/// Why the catalog held a value back.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ErratumKind {
    /// The value failed one of the catalog's checks, such as being outside what is possible.
    FailedCheck,
    /// The catalog's reader for the brand doubts it.
    Doubted,
    /// A catalog rule leaves it out, such as a result measured on molded pieces.
    ExcludedByRule,
    /// The whole sheet is held back: no value was read from it.
    SheetHeldBack,
    /// The sheet could not be fetched when last checked; the values read from it before are kept.
    NotFetched,
    /// The sheet's reader failed on it when last checked; the values read from it before are kept.
    NotRead,
}

impl ErratumKind {
    /// The kind the catalog names `id`; `None` for one this Prism3D does not know, which opening
    /// the catalog refuses.
    pub fn of(id: &str) -> Option<Self> {
        match id {
            "failed_check" => Some(Self::FailedCheck),
            "doubted" => Some(Self::Doubted),
            "excluded_by_rule" => Some(Self::ExcludedByRule),
            "sheet_held_back" => Some(Self::SheetHeldBack),
            "not_fetched" => Some(Self::NotFetched),
            "not_read" => Some(Self::NotRead),
            _ => None,
        }
    }
}

/// One result from a data sheet, such as tensile strength along X-Y.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Measurement {
    /// Such as `tensile_strength` or `vicat_softening`.
    pub property: String,
    /// `XY`, `Z`, or `None` when the sheet does not say.
    pub direction: Option<String>,
    /// The one result the sheet gives; `None` when it gives only a range or a bound.
    pub value: Option<f64>,
    pub plus_minus: Option<f64>,
    /// The lowest the sheet gives, for a range or a lower bound such as `> 30`.
    pub low: Option<f64>,
    /// The highest the sheet gives, for a range or an upper bound such as `< 35`.
    pub high: Option<f64>,
    /// The sheet gives the value as approximate, such as `~1.24`.
    pub approximate: bool,
    /// How the test pieces were made, for a result that depends on it; `None` when the sheet does
    /// not say, or for a property of the plastic itself, such as density.
    pub made: Option<Made>,
    pub unit: String,
    /// The test standard, such as `ISO 527`.
    pub standard: Option<String>,
    /// The catalog this result came from. A filament's results can come from more than one: each
    /// property and direction is taken from the catalog that wins it.
    pub source: Source,
}

/// How the pieces a result was measured on were made.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Made {
    /// Printed, as a person's own parts are.
    Printed,
    /// Injection moulded.
    Moulded,
    /// Printed, then annealed.
    Annealed,
}

impl Made {
    /// How the catalog's `id` says the pieces were made; `None` for a way this Prism3D does not
    /// know, which opening the catalog refuses.
    pub fn of(id: &str) -> Option<Self> {
        match id {
            "printed" => Some(Self::Printed),
            "moulded" => Some(Self::Moulded),
            "annealed" => Some(Self::Annealed),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Drying {
    /// °C.
    pub temperature: Option<f64>,
    pub hours: Option<f64>,
}

impl Drying {
    /// `None` when neither is known.
    pub fn of(temperature: Option<f64>, hours: Option<f64>) -> Option<Self> {
        (temperature.is_some() || hours.is_some()).then_some(Self { temperature, hours })
    }
}

#[derive(Debug, Clone, Serialize)]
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
    pub discontinued: bool,
    /// How this color is sold, and where.
    pub sizes: Vec<Size>,
    /// Where each value above came from, by its field name.
    pub sources: Sources,
}

/// A way a color is sold.
#[derive(Debug, Clone, PartialEq, Serialize)]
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
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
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
