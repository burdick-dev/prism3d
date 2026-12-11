//! The Open Filament Database snapshot as it is published (`all.json`). Only the fields the
//! catalog shows are read; the rest are ignored, so a new field in the dataset changes nothing.

use std::collections::BTreeMap;

use serde::Deserialize;

#[derive(Debug, Deserialize)]
pub struct Snapshot {
    pub version: String,
    pub attribution: Attribution,
    #[serde(default)]
    pub brands: Vec<Brand>,
    #[serde(default)]
    pub filaments: Vec<SourceFilament>,
    #[serde(default)]
    pub variants: Vec<Variant>,
    #[serde(default)]
    pub sizes: Vec<SourceSize>,
    #[serde(default)]
    pub stores: Vec<Store>,
    #[serde(default)]
    pub purchase_links: Vec<PurchaseLink>,
}

#[derive(Debug, Deserialize)]
pub struct Attribution {
    pub text: String,
}

#[derive(Debug, Deserialize)]
pub struct Brand {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Deserialize)]
pub struct SourceFilament {
    pub id: String,
    pub name: String,
    pub brand_id: String,
    pub material: String,
    pub density: Option<f64>,
    pub min_print_temperature: Option<f64>,
    pub max_print_temperature: Option<f64>,
    pub min_bed_temperature: Option<f64>,
    pub max_bed_temperature: Option<f64>,
    pub dry_temperature: Option<f64>,
    /// Hours.
    pub dry_time: Option<f64>,
    pub data_sheet_url: Option<String>,
    pub safety_sheet_url: Option<String>,
    /// Millimeters, plus or minus.
    pub diameter_tolerance: Option<f64>,
    pub min_chamber_temperature: Option<f64>,
    pub max_chamber_temperature: Option<f64>,
    pub chamber_temperature: Option<f64>,
    /// Percent.
    pub min_fan_speed: Option<f64>,
    pub max_fan_speed: Option<f64>,
    /// mm³/s.
    pub max_volumetric_speed: Option<f64>,
    /// mm/s.
    pub min_print_speed: Option<f64>,
    pub max_print_speed: Option<f64>,
    /// `required`, `recommended` or `not_needed`.
    pub enclosure: Option<String>,
    /// Millimeters.
    pub min_nozzle_diameter: Option<f64>,
    pub shore_hardness_a: Option<f64>,
    pub shore_hardness_d: Option<f64>,
    /// Test results from the maker's data sheet.
    #[serde(default)]
    pub mechanical: Vec<Mechanical>,
    #[serde(default)]
    pub discontinued: bool,
}

/// One result from a data sheet, such as tensile strength along X-Y.
#[derive(Debug, Deserialize)]
pub struct Mechanical {
    pub property: String,
    /// `XY`, `Z`, or `unknown`.
    pub direction: Option<String>,
    pub value: f64,
    pub plus_minus: Option<f64>,
    pub unit: String,
    pub standard: Option<String>,
    /// How the test pieces were made, when the sheet says.
    pub specimen: Option<Specimen>,
}

/// The test pieces a result was measured on.
#[derive(Debug, Deserialize)]
pub struct Specimen {
    /// `printed` or `molded`.
    pub process: Option<String>,
}

/// One color of a filament.
#[derive(Debug, Deserialize)]
pub struct Variant {
    pub id: String,
    pub filament_id: String,
    pub name: String,
    pub color_hex: Option<String>,
    /// More than one hex for a multicolor filament; `null` for most.
    pub color_hexes: Option<Vec<String>>,
    /// HueForge's transmission distance.
    pub transmission_distance: Option<f64>,
    /// Flags such as `silk` or `glow`. Only those set to `true` apply; `null` when none are recorded.
    pub traits: Option<BTreeMap<String, bool>>,
    /// Codes in color standards, such as `ral` or `pantone`.
    pub color_standards: Option<BTreeMap<String, String>>,
    #[serde(default)]
    pub discontinued: bool,
}

/// A way one color is sold: its weight, diameter, and spool.
#[derive(Debug, Deserialize)]
pub struct SourceSize {
    pub id: String,
    pub variant_id: String,
    /// Grams of filament.
    pub filament_weight: Option<f64>,
    /// Millimeters.
    pub diameter: Option<f64>,
    /// The older way to mark a refill. Newer rows say so in `container_material` instead.
    #[serde(default)]
    pub spool_refill: bool,
    /// `cardboard`, `plastic`, or `refill` for filament sold without a spool.
    pub container_material: Option<String>,
    /// Grams.
    pub empty_spool_weight: Option<f64>,
    /// Millimeters.
    pub container_outer_diameter: Option<f64>,
    pub container_width: Option<f64>,
    pub container_hole_diameter: Option<f64>,
    /// The maker's own number for this size.
    pub article_number: Option<String>,
    /// The barcode.
    pub gtin: Option<String>,
    /// The barcode's older name, read only when `gtin` is missing.
    pub ean: Option<String>,
    #[serde(default)]
    pub discontinued: bool,
}

impl SourceSize {
    /// Sold without a spool, by either way the dataset marks it.
    pub fn is_refill(&self) -> bool {
        self.spool_refill || self.container_material.as_deref() == Some("refill")
    }

    pub fn barcode(&self) -> Option<&str> {
        self.gtin.as_deref().or(self.ean.as_deref())
    }
}

#[derive(Debug, Deserialize)]
pub struct Store {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Deserialize)]
pub struct PurchaseLink {
    pub store_id: String,
    pub size_id: String,
    pub url: String,
    #[serde(default)]
    pub spool_refill: bool,
}
