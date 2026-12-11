//! SpoolmanDB's compiled `filaments.json`: one row for each way a color is sold. Only the
//! fields the catalog shows are read.

use serde::Deserialize;

#[derive(Debug, Deserialize)]
pub struct Row {
    pub id: String,
    pub manufacturer: String,
    /// The color's name.
    pub name: String,
    pub material: String,
    pub density: Option<f64>,
    /// Grams of filament.
    pub weight: Option<f64>,
    /// Grams of the empty spool.
    pub spool_weight: Option<f64>,
    /// Millimeters.
    pub diameter: Option<f64>,
    /// `rrggbb`, without `#`.
    pub color_hex: Option<String>,
    pub color_hexes: Option<Vec<String>>,
    pub transmission_distance: Option<f64>,
    pub extruder_temp: Option<f64>,
    pub extruder_temp_range: Option<[f64; 2]>,
    pub bed_temp: Option<f64>,
    pub bed_temp_range: Option<[f64; 2]>,
    /// `matte` or `glossy`.
    pub finish: Option<String>,
    /// `sparkle` or `marble`.
    pub pattern: Option<String>,
    #[serde(default)]
    pub translucent: bool,
    #[serde(default)]
    pub glow: bool,
}
