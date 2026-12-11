//! FilamentColors.xyz swatches, as the image build gathers them from its API (`/api/swatch/`):
//! `{"swatches": [...]}`. Each swatch is a printed sample, measured and photographed. Only the
//! fields the catalog shows are read.

use serde::Deserialize;

#[derive(Debug, Default, Deserialize)]
pub struct Swatches {
    #[serde(default)]
    pub swatches: Vec<Swatch>,
}

#[derive(Debug, Deserialize)]
pub struct Swatch {
    pub id: u64,
    pub manufacturer: Named,
    pub color_name: String,
    /// The material, such as `PLA` or `PLA Matte`.
    pub filament_type: Named,
    /// Measured, `rrggbb` without `#`.
    pub hex_color: Option<String>,
    pub lab_l: Option<f64>,
    pub lab_a: Option<f64>,
    pub lab_b: Option<f64>,
    /// Measured transmission distance.
    pub td: Option<f64>,
    pub image_front: Option<String>,
    pub image_back: Option<String>,
    pub closest_pms_1: Option<Code>,
    pub closest_ral_1: Option<Code>,
    #[serde(default = "published")]
    pub published: bool,
}

fn published() -> bool {
    true
}

#[derive(Debug, Deserialize)]
pub struct Named {
    pub name: String,
}

#[derive(Debug, Deserialize)]
pub struct Code {
    pub code: String,
}
