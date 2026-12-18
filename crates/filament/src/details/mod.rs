//! A spool's own copy of what the catalog says about its filament, color and size (#123, custom
//! spools). It is copied when the spool is added, kept in step with the catalog while the spool
//! is linked, and read by everything that shows the spool. Links and photos are not copied.
//!
//! The copy is stored as JSON with a `schema` number, so a copy written under one catalog schema
//! can still be read after a later one changes what is copied.

mod copy;
mod custom;
mod effective;
mod link;

use std::collections::BTreeMap;

use serde::Deserialize;
use serde::Serialize;

use crate::catalog::ColorEntry;
use crate::catalog::Drying;
use crate::catalog::Entry;
use crate::catalog::FilamentEntry;
use crate::catalog::Hardness;
use crate::catalog::Made;
use crate::catalog::Range;
use crate::catalog::Spool;

pub use copy::SizeKey;
pub use copy::guess_size;
pub use custom::hex_color;
pub use effective::Edits;
pub use effective::Effective;
pub use effective::changed;
pub use link::Difference;
pub use link::differences;
pub use link::kept;

/// The schema of the copy this code writes. A copy names the schema it was written with.
pub const SCHEMA: u32 = 1;

/// Which source each value came from, by field name, as the catalog names sources.
pub type SourceIds = BTreeMap<String, String>;

/// Everything a spool knows about what it is.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Details {
    pub schema: u32,
    /// The catalog version the copy was taken from; `None` for values no catalog gave.
    pub catalog_version: Option<String>,
    /// The credit for the catalogs the copied values came from.
    pub credit: Option<String>,
    /// The brand's name.
    pub brand: String,
    pub filament: FilamentDetails,
    pub color: ColorDetails,
    /// The sizes the color is sold in, without their store links.
    pub sizes: Vec<SizeDetails>,
    /// The size this spool is.
    pub size: SizeDetails,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FilamentDetails {
    /// The catalog filament it was copied from.
    pub id: Option<String>,
    pub name: String,
    pub material: String,
    /// Millimeters, smallest first.
    pub diameters: Vec<f64>,
    pub diameter_tolerance: Option<f64>,
    /// g/cm³.
    pub density: Option<f64>,
    pub nozzle: Option<Range>,
    pub bed: Option<Range>,
    pub chamber: Option<Range>,
    pub drying: Option<Drying>,
    pub fan: Option<Range>,
    pub max_flow: Option<f64>,
    pub print_speed: Option<Range>,
    pub enclosure: Option<String>,
    pub min_nozzle: Option<f64>,
    pub shore_hardness: Option<Hardness>,
    pub discontinued: bool,
    /// Data sheet results, without links to the sheets.
    pub datasheet: Vec<MeasurementDetails>,
    pub sources: SourceIds,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ColorDetails {
    /// The catalog color it was copied from.
    pub id: Option<String>,
    pub name: String,
    pub hex: Option<String>,
    pub hexes: Vec<String>,
    pub transmission_distance: Option<f64>,
    pub lab: Option<[f64; 3]>,
    pub ral: Option<String>,
    pub pantone: Option<String>,
    pub traits: Vec<String>,
    pub discontinued: bool,
    pub sources: SourceIds,
}

/// A size, as the catalog sells it or as a spool is. Every part can be unknown.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SizeDetails {
    /// Grams of filament.
    pub weight: Option<f64>,
    /// Millimeters.
    pub diameter: Option<f64>,
    pub refill: Option<bool>,
    pub empty_spool_weight: Option<f64>,
    pub barcode: Option<String>,
    pub sku: Option<String>,
    pub spool: Option<Spool>,
    pub sources: SourceIds,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MeasurementDetails {
    pub property: String,
    /// `XY`, `Z`, or `None` when the sheet does not say.
    pub direction: Option<String>,
    /// The one result; `None` when there is only a range or a bound.
    pub value: Option<f64>,
    pub plus_minus: Option<f64>,
    /// The lowest, for a range or a lower bound.
    pub low: Option<f64>,
    /// The highest, for a range or an upper bound.
    pub high: Option<f64>,
    /// The value is approximate.
    pub approximate: bool,
    /// How the test pieces were made, when that is known and matters.
    pub made: Option<Made>,
    pub unit: String,
    pub standard: Option<String>,
    /// The catalog the result came from; `None` for one the person typed.
    pub source: Option<String>,
}

impl Details {
    /// The names and few values lists show, in the shape the catalog's entries have, so a list
    /// reads a spool the same way whether its values come from the catalog or from the spool.
    pub fn entry(&self) -> Entry {
        let filament = &self.filament;
        let color = &self.color;
        Entry {
            filament: FilamentEntry {
                id: filament.id.clone().unwrap_or_default(),
                brand: self.brand.clone(),
                name: filament.name.clone(),
                material: filament.material.clone(),
                diameters: filament.diameters.clone(),
                drying: filament.drying,
                density: filament.density,
            },
            color: ColorEntry {
                id: color.id.clone().unwrap_or_default(),
                name: color.name.clone(),
                hex: color.hex.clone(),
                hexes: color.hexes.clone(),
                transmission_distance: color.transmission_distance,
            },
        }
    }
}
