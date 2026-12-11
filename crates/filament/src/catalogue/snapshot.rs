//! The Open Filament Database snapshot as it is published (`all.json`). Only the fields the
//! catalogue shows are read; the rest are ignored, so a new field in the dataset changes nothing.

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
    #[serde(default)]
    pub discontinued: bool,
}

/// One colour of a filament.
#[derive(Debug, Deserialize)]
pub struct Variant {
    pub id: String,
    pub filament_id: String,
    pub name: String,
    pub color_hex: Option<String>,
    /// More than one hex for a multicolour filament; `null` for most.
    pub color_hexes: Option<Vec<String>>,
    /// HueForge's transmission distance.
    pub transmission_distance: Option<f64>,
    /// Flags such as `silk` or `glow`. Only those set to `true` apply; `null` when none are recorded.
    pub traits: Option<BTreeMap<String, bool>>,
    #[serde(default)]
    pub discontinued: bool,
}

/// A way one colour is sold: its weight, diameter, and spool.
#[derive(Debug, Deserialize)]
pub struct SourceSize {
    pub id: String,
    pub variant_id: String,
    /// Grams of filament.
    pub filament_weight: Option<f64>,
    /// Millimetres.
    pub diameter: Option<f64>,
    /// The older way to mark a refill. Newer rows say so in `container_material` instead.
    #[serde(default)]
    pub spool_refill: bool,
    /// `cardboard`, `plastic`, or `refill` for filament sold without a spool.
    pub container_material: Option<String>,
    /// Grams.
    pub empty_spool_weight: Option<f64>,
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
