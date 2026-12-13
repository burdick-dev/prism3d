//! Copying a catalog color onto a spool, and finding which of its sizes the spool is.

use std::collections::BTreeSet;

use serde::Deserialize;

use super::ColorDetails;
use super::Details;
use super::FilamentDetails;
use super::MeasurementDetails;
use super::SCHEMA;
use super::SizeDetails;
use crate::catalog::Color;
use crate::catalog::Filament;
use crate::catalog::Size;
use crate::catalog::Source;

/// The filament's links, which a copy leaves out with the sources they came from.
const LINKS: [&str; 2] = ["data_sheet_url", "safety_sheet_url"];

/// A size as Add a spool names it: its weight, diameter and whether it is a refill.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub struct SizeKey {
    pub weight: f64,
    pub diameter: f64,
    pub refill: bool,
}

impl SizeKey {
    fn names(self, size: &Size) -> bool {
        size.weight == self.weight && size.diameter == self.diameter && size.refill == self.refill
    }
}

impl Details {
    /// Everything the catalog has for `color` of `filament`, with `size` as the spool's size,
    /// from catalog `version`. Store links, sheet links and photos are left out. The credit is the
    /// caller's to set, from the catalog's sources table.
    pub fn copy(
        filament: &Filament,
        color: &Color,
        size: SizeDetails,
        version: Option<&str>,
    ) -> Self {
        Self {
            schema: SCHEMA,
            catalog_version: version.map(str::to_string),
            credit: None,
            brand: filament.brand.name.clone(),
            filament: filament_details(filament),
            color: color_details(color),
            sizes: color.sizes.iter().map(size_details).collect(),
            size,
        }
    }

    /// Every source a copied value names, for the copy's credit.
    pub fn sources(&self) -> BTreeSet<Source> {
        let maps = [
            &self.filament.sources,
            &self.color.sources,
            &self.size.sources,
        ];
        let named = maps
            .into_iter()
            .flat_map(|map| map.values())
            .chain(self.sizes.iter().flat_map(|size| size.sources.values()))
            .chain(
                self.filament
                    .datasheet
                    .iter()
                    .filter_map(|m| m.source.as_ref()),
            );
        named.filter_map(|id| Source::from_id(id)).collect()
    }
}

pub(super) fn filament_details(filament: &Filament) -> FilamentDetails {
    FilamentDetails {
        id: Some(filament.id.clone()),
        name: filament.name.clone(),
        material: filament.material.clone(),
        diameters: filament.diameters.clone(),
        diameter_tolerance: filament.diameter_tolerance,
        density: filament.density,
        nozzle: filament.nozzle,
        bed: filament.bed,
        chamber: filament.chamber,
        drying: filament.drying,
        fan: filament.fan,
        max_flow: filament.max_flow,
        print_speed: filament.print_speed,
        enclosure: filament.enclosure.clone(),
        min_nozzle: filament.min_nozzle,
        shore_hardness: filament.shore_hardness,
        discontinued: filament.discontinued,
        datasheet: filament
            .datasheet
            .iter()
            .map(|measurement| MeasurementDetails {
                property: measurement.property.clone(),
                direction: measurement.direction.clone(),
                value: measurement.value,
                plus_minus: measurement.plus_minus,
                unit: measurement.unit.clone(),
                standard: measurement.standard.clone(),
                source: Some(measurement.source.id().to_string()),
            })
            .collect(),
        sources: filament
            .sources
            .ids()
            .into_iter()
            .filter(|(field, _)| !LINKS.contains(&field.as_str()))
            .collect(),
    }
}

fn color_details(color: &Color) -> ColorDetails {
    let measured = color.measured.as_ref();
    ColorDetails {
        id: Some(color.id.clone()),
        name: color.name.clone(),
        hex: color.hex.clone(),
        hexes: color.hexes.clone(),
        transmission_distance: color.transmission_distance,
        lab: color.lab,
        ral: color.ral.clone(),
        pantone: color.pantone.clone(),
        traits: color.traits.clone(),
        measured_hex: measured.and_then(|measured| measured.hex.clone()),
        measured_transmission_distance: measured.and_then(|m| m.transmission_distance),
        discontinued: color.discontinued,
        sources: color.sources.ids(),
    }
}

fn size_details(size: &Size) -> SizeDetails {
    SizeDetails {
        weight: Some(size.weight),
        diameter: Some(size.diameter),
        refill: Some(size.refill),
        empty_spool_weight: size.empty_spool_weight,
        barcode: size.barcode.clone(),
        sku: size.sku.clone(),
        spool: size.spool,
        sources: size.sources.ids(),
    }
}

/// The size of `color` a spool is. A size the person chose (`key`) is taken from the catalog when
/// the color is sold in it, and kept as chosen when not. Otherwise it is guessed: the size whose
/// weight is the spool's `starting` weight and that is a refill when the spool is, else the
/// color's only size, else only the diameter when the filament comes in one, else nothing.
pub fn guess_size(
    filament: &Filament,
    color: &Color,
    key: Option<SizeKey>,
    starting: f64,
    refill: bool,
) -> SizeDetails {
    if let Some(key) = key {
        return match color.sizes.iter().find(|size| key.names(size)) {
            Some(size) => size_details(size),
            None => SizeDetails {
                weight: Some(key.weight),
                diameter: Some(key.diameter),
                refill: Some(key.refill),
                ..SizeDetails::default()
            },
        };
    }
    let same = color
        .sizes
        .iter()
        .find(|size| size.weight == starting && size.refill == refill);
    match (same, color.sizes.as_slice(), filament.diameters.as_slice()) {
        (Some(size), _, _) | (None, [size], _) => size_details(size),
        (None, _, [diameter]) => SizeDetails {
            diameter: Some(*diameter),
            ..SizeDetails::default()
        },
        _ => SizeDetails::default(),
    }
}

impl SizeDetails {
    /// The size a spool's copy names, to find it again in a newer catalog. `None` when the copy
    /// does not know its weight, diameter and whether it is a refill.
    pub fn key(&self) -> Option<SizeKey> {
        Some(SizeKey {
            weight: self.weight?,
            diameter: self.diameter?,
            refill: self.refill?,
        })
    }
}
