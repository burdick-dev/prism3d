//! The OpenPrintTag material database, as the image build gathers it: every YAML file under the
//! repository's `data/brands`, `data/materials` and `data/material-packages`, each folder as one
//! list. Only the fields the catalog shows are read.

use serde::Deserialize;

#[derive(Debug, Default, Deserialize)]
pub struct Database {
    #[serde(default)]
    pub brands: Vec<Brand>,
    #[serde(default)]
    pub materials: Vec<Material>,
    #[serde(default)]
    pub packages: Vec<Package>,
}

#[derive(Debug, Deserialize)]
pub struct Brand {
    pub slug: String,
    pub name: String,
}

#[derive(Debug, Deserialize)]
pub struct Slug {
    pub slug: String,
}

/// One color of one product, such as "PLA Galaxy Black".
#[derive(Debug, Deserialize)]
pub struct Material {
    pub uuid: Option<String>,
    pub slug: String,
    pub brand: Slug,
    /// The product and color together.
    pub name: String,
    /// `FFF` for filament; resins and others are left out.
    pub class: Option<String>,
    /// The material, such as `PLA`.
    #[serde(rename = "type")]
    pub material: Option<String>,
    /// The material's short name, such as `BIO`, read when `type` is missing.
    pub abbreviation: Option<String>,
    pub primary_color: Option<ColorValue>,
    #[serde(default)]
    pub secondary_colors: Vec<ColorValue>,
    /// Traits such as `silk` or `matte`.
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub properties: Properties,
}

#[derive(Debug, Deserialize)]
pub struct ColorValue {
    /// `#rrggbbaa`.
    pub color_rgba: Option<String>,
    /// CIE L*a*b*.
    pub color_lab: Option<[f64; 3]>,
    pub color_ral: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
pub struct Properties {
    pub density: Option<f64>,
    pub min_print_temperature: Option<f64>,
    pub max_print_temperature: Option<f64>,
    pub min_bed_temperature: Option<f64>,
    pub max_bed_temperature: Option<f64>,
    pub chamber_temperature: Option<f64>,
    pub min_chamber_temperature: Option<f64>,
    pub max_chamber_temperature: Option<f64>,
    pub drying_temperature: Option<f64>,
    /// Minutes.
    pub drying_time: Option<f64>,
    pub hardness_shore_a: Option<f64>,
    pub hardness_shore_d: Option<f64>,
}

/// A way one material is sold.
#[derive(Debug, Deserialize)]
pub struct Package {
    pub material: Slug,
    /// Grams of filament.
    pub nominal_netto_full_weight: Option<f64>,
    /// Millimeters.
    pub filament_diameter: Option<f64>,
    pub filament_diameter_tolerance: Option<f64>,
    #[serde(default, deserialize_with = "code")]
    pub gtin: Option<String>,
    /// The maker's own number.
    #[serde(default, deserialize_with = "code")]
    pub brand_specific_id: Option<String>,
}

/// A code YAML may have read as a number, such as a GTIN without quotes, kept as text.
fn code<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Option<String>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Code {
        Text(String),
        Number(u64),
    }
    Ok(
        Option::<Code>::deserialize(deserializer)?.map(|code| match code {
            Code::Text(text) => text,
            Code::Number(number) => number.to_string(),
        }),
    )
}
