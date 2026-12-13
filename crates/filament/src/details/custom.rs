//! A custom spool's values (#123, custom spools): a spool of a filament or color the catalog does
//! not have. Its values are typed, or copied from a catalog filament or from another spool and
//! then changed, and it is linked to no catalog color.

use super::ColorDetails;
use super::Details;
use super::Edits;
use super::SCHEMA;
use super::SizeDetails;
use super::SizeKey;
use super::copy::filament_details;
use crate::catalog::Filament;
use crate::catalog::SizeSummary;

/// What a spool cannot be without, by the key its value has, in the words a refusal uses.
const NEEDED: [(&str, &str); 4] = [
    ("brand", "a brand"),
    ("filament.name", "a product name"),
    ("filament.material", "a material"),
    ("color.name", "a colour name"),
];

impl Details {
    /// Everything the catalog has for `filament` but a color, from catalog `version`, for a custom
    /// spool of a color the catalog lacks. Its sizes are the ones the filament is sold in, in any
    /// color.
    pub fn of_filament(filament: &Filament, version: Option<&str>) -> Self {
        Self {
            schema: SCHEMA,
            catalog_version: version.map(str::to_string),
            credit: None,
            brand: filament.brand.name.clone(),
            filament: filament_details(filament),
            color: ColorDetails::default(),
            sizes: filament.sizes.iter().map(summary_details).collect(),
            size: SizeDetails::default(),
        }
    }

    /// A custom spool's copy: these values in the size `size`, with `values` in place of the
    /// ones they name, and no link to a catalog filament or color. The size is the one these
    /// values have by that weight, diameter and refill, or only those three when they have none.
    /// Refuses, in words, what [`Details::checked`] and [`Details::effective`] refuse.
    pub fn custom(&self, values: &Edits, size: SizeKey) -> Result<Self, String> {
        let mut base = self.clone();
        base.size = std::iter::once(&self.size)
            .chain(&self.sizes)
            .find(|known| known.key() == Some(size))
            .cloned()
            .unwrap_or_else(|| SizeDetails {
                weight: Some(size.weight),
                diameter: Some(size.diameter),
                refill: Some(size.refill),
                ..SizeDetails::default()
            });
        let mut details = base.effective(values)?.details;
        details.schema = SCHEMA;
        details.filament.id = None;
        details.color.id = None;
        // A spool is one diameter, the one its size is, wherever it is shown.
        details.filament.diameters = vec![size.diameter];
        details.checked()
    }

    /// These values, with the hex written as the catalog writes it, or the words for what they
    /// lack: a brand, a product name, a material or a colour name, or a hex that is not one.
    pub fn checked(mut self) -> Result<Self, String> {
        self.color.hex = self.color.hex.as_deref().map(hex_color).transpose()?;
        let named = |key: &str| match key {
            "brand" => &self.brand,
            "filament.name" => &self.filament.name,
            "filament.material" => &self.filament.material,
            _ => &self.color.name,
        };
        let missing: Vec<&str> = NEEDED
            .iter()
            .filter(|(key, _)| named(key).trim().is_empty())
            .map(|(_, words)| *words)
            .collect();
        match missing.split_last() {
            None => Ok(self),
            Some((last, [])) => Err(format!("A spool needs {last}.")),
            Some((last, rest)) => Err(format!("A spool needs {} and {last}.", rest.join(", "))),
        }
    }
}

/// A hex color as the catalog writes it, `#5EBDDB`, from one typed with or without the `#`.
pub fn hex_color(typed: &str) -> Result<String, String> {
    let digits = typed.trim().trim_start_matches('#');
    if digits.len() == 6 && digits.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        Ok(format!("#{}", digits.to_ascii_uppercase()))
    } else {
        Err(format!(
            "{typed} is not a hex color. Type six digits, such as #4A4A4A."
        ))
    }
}

fn summary_details(size: &SizeSummary) -> SizeDetails {
    SizeDetails {
        weight: Some(size.weight),
        diameter: Some(size.diameter),
        refill: Some(size.refill),
        empty_spool_weight: size.empty_spool_weight,
        spool: size.spool,
        sources: size.sources.ids(),
        ..SizeDetails::default()
    }
}
