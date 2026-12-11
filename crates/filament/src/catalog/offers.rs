//! Each other catalog read as a list of offers: one color, with what that catalog knows about it
//! and its filament, ready to merge (ADR 0016).

use std::collections::HashMap;

use uuid::Uuid;

use super::Drying;
use super::Hardness;
use super::Measured;
use super::Range;
use super::Size;
use super::Source;
use super::filamentcolors;
use super::matching;
use super::matching::Words;
use super::openprinttag;
use super::spoolmandb;

/// One color as another catalog has it.
#[derive(Debug)]
pub(super) struct Offer {
    pub(super) source: Source,
    /// The id a color added from this offer gets.
    pub(super) id: String,
    pub(super) brand: String,
    pub(super) material: String,
    /// The name a filament added for this offer gets, such as `PLA Matte`.
    pub(super) product: String,
    /// The color's name. It can repeat words of the product's name; those are left out when the
    /// color is added to a filament that has them.
    pub(super) name: String,
    /// The material, product and color names' words, without the brand's.
    pub(super) words: Words,
    pub(super) hex: Option<String>,
    pub(super) filament: Facts,
    pub(super) color: Shade,
    pub(super) sizes: Vec<Size>,
}

impl Offer {
    /// Takes what `later`, another record of the same color from the same catalog, knows and this
    /// offer does not. Values already known are kept; sizes are not taken.
    fn fill(&mut self, later: Self) {
        fn keep<T>(value: &mut Option<T>, offered: Option<T>) {
            if value.is_none() {
                *value = offered;
            }
        }
        keep(&mut self.hex, later.hex);
        let (facts, more) = (&mut self.filament, later.filament);
        keep(&mut facts.density, more.density);
        keep(&mut facts.diameter_tolerance, more.diameter_tolerance);
        keep(&mut facts.nozzle, more.nozzle);
        keep(&mut facts.bed, more.bed);
        keep(&mut facts.chamber, more.chamber);
        keep(&mut facts.drying, more.drying);
        keep(&mut facts.shore_hardness, more.shore_hardness);
        let (shade, more) = (&mut self.color, later.color);
        if shade.hexes.is_empty() {
            shade.hexes = more.hexes;
        }
        if shade.traits.is_empty() {
            shade.traits = more.traits;
        }
        keep(&mut shade.transmission_distance, more.transmission_distance);
        keep(&mut shade.lab, more.lab);
        keep(&mut shade.ral, more.ral);
        keep(&mut shade.pantone, more.pantone);
        keep(&mut shade.measured, more.measured);
    }
}

/// What an offer knows about the filament.
#[derive(Debug, Default)]
pub(super) struct Facts {
    pub(super) density: Option<f64>,
    pub(super) diameter_tolerance: Option<f64>,
    pub(super) nozzle: Option<Range>,
    pub(super) bed: Option<Range>,
    pub(super) chamber: Option<Range>,
    pub(super) drying: Option<Drying>,
    pub(super) shore_hardness: Option<Hardness>,
}

/// What an offer knows about the color, besides its hex.
#[derive(Debug, Default)]
pub(super) struct Shade {
    pub(super) hexes: Vec<String>,
    pub(super) transmission_distance: Option<f64>,
    pub(super) lab: Option<[f64; 3]>,
    pub(super) ral: Option<String>,
    pub(super) pantone: Option<String>,
    pub(super) traits: Vec<String>,
    pub(super) measured: Option<Measured>,
}

/// A stable id for something only another catalog has, the same in every build.
pub(super) fn id(name: &str) -> String {
    Uuid::new_v5(
        &Uuid::NAMESPACE_URL,
        format!("prism3d:catalog:{name}").as_bytes(),
    )
    .to_string()
}

pub(super) fn openprinttag_offers(database: openprinttag::Database) -> Vec<Offer> {
    let brands: HashMap<&str, &str> = database
        .brands
        .iter()
        .map(|brand| (brand.slug.as_str(), brand.name.as_str()))
        .collect();
    let mut packages: HashMap<&str, Vec<&openprinttag::Package>> = HashMap::new();
    for package in &database.packages {
        packages
            .entry(package.material.slug.as_str())
            .or_default()
            .push(package);
    }
    database
        .materials
        .iter()
        .filter(|material| material.class.as_deref() == Some("FFF"))
        .map(|material| {
            let brand = brands
                .get(material.brand.slug.as_str())
                .map_or(material.brand.slug.as_str(), |name| name);
            let sold = packages
                .get(material.slug.as_str())
                .map(Vec::as_slice)
                .unwrap_or_default();
            openprinttag_offer(material, brand, sold)
        })
        .collect()
}

/// One OpenPrintTag material, a color of one product, with the ways it is sold.
fn openprinttag_offer(
    material: &openprinttag::Material,
    brand: &str,
    sold: &[&openprinttag::Package],
) -> Offer {
    const FROM: Source = Source::OpenPrintTag;
    let kind = material
        .material
        .clone()
        .or_else(|| material.abbreviation.clone())
        .unwrap_or_default();
    let primary = material.primary_color.as_ref();
    let sizes = sold
        .iter()
        .filter_map(|package| {
            let mut size = Size::new(
                package.nominal_netto_full_weight?,
                package.filament_diameter?,
                false,
            );
            let barcode = package.gtin.clone();
            size.offer(FROM, None, barcode, package.brand_specific_id.clone(), None);
            Some(size)
        })
        .collect();
    let mut filament = openprinttag_facts(&material.properties);
    filament.diameter_tolerance = sold
        .iter()
        .find_map(|package| package.filament_diameter_tolerance);
    let hex = primary
        .and_then(|color| color.color_rgba.as_deref())
        .and_then(matching::hex);
    // A multicolor filament lists every color, the primary first; a single color lists none.
    let mut hexes: Vec<String> = material
        .secondary_colors
        .iter()
        .filter_map(|color| color.color_rgba.as_deref().and_then(matching::hex))
        .collect();
    if !hexes.is_empty()
        && let Some(primary) = &hex
    {
        hexes.insert(0, primary.clone());
    }
    Offer {
        source: FROM,
        id: material
            .uuid
            .clone()
            .unwrap_or_else(|| id(&format!("openprinttag:{}", material.slug))),
        brand: brand.to_string(),
        material: kind.clone(),
        product: kind.clone(),
        name: material.name.clone(),
        words: matching::words(&[&kind, &material.name], brand),
        hex,
        filament,
        color: Shade {
            hexes,
            lab: primary.and_then(|color| color.color_lab),
            ral: primary.and_then(|color| color.color_ral.clone()),
            traits: material.tags.clone(),
            ..Shade::default()
        },
        sizes,
    }
}

fn openprinttag_facts(properties: &openprinttag::Properties) -> Facts {
    Facts {
        density: properties.density,
        diameter_tolerance: None,
        nozzle: Range::of(
            properties.min_print_temperature,
            properties.max_print_temperature,
        ),
        bed: Range::of(
            properties.min_bed_temperature,
            properties.max_bed_temperature,
        ),
        chamber: Range::of(
            properties
                .min_chamber_temperature
                .or(properties.chamber_temperature),
            properties
                .max_chamber_temperature
                .or(properties.chamber_temperature),
        ),
        drying: Drying::of(
            properties.drying_temperature,
            properties.drying_time.map(|minutes| minutes / 60.0),
        ),
        shore_hardness: Hardness::of(properties.hardness_shore_a, properties.hardness_shore_d),
    }
}

pub(super) fn spoolmandb_offers(rows: Vec<spoolmandb::Row>) -> Vec<Offer> {
    const FROM: Source = Source::SpoolmanDb;
    // One row for each way a color is sold; one offer for each color.
    let mut offers: Vec<Offer> = Vec::new();
    let mut seen: HashMap<(String, String, String), usize> = HashMap::new();
    for row in rows {
        let key = (
            row.manufacturer.clone(),
            row.material.clone(),
            row.name.clone(),
        );
        let at = match seen.get(&key) {
            // A later row of the same color can know what an earlier one did not.
            Some(&at) => {
                offers[at].fill(spoolmandb_offer(&row));
                at
            }
            None => {
                offers.push(spoolmandb_offer(&row));
                seen.insert(key, offers.len() - 1);
                offers.len() - 1
            }
        };
        if let (Some(weight), Some(diameter)) = (row.weight, row.diameter) {
            let mut size = Size::new(weight, diameter, false);
            size.offer(FROM, row.spool_weight, None, None, None);
            offers[at].sizes.push(size);
        }
    }
    offers
}

fn spoolmandb_offer(row: &spoolmandb::Row) -> Offer {
    let range = |single: Option<f64>, range: Option<[f64; 2]>| {
        range
            .map(|[min, max]| Range::of(Some(min), Some(max)))
            .unwrap_or_else(|| Range::of(single, single))
    };
    let traits = [
        row.finish.clone(),
        row.pattern.clone(),
        row.translucent.then(|| "translucent".to_string()),
        row.glow.then(|| "glow".to_string()),
    ]
    .into_iter()
    .flatten()
    .collect();
    Offer {
        source: Source::SpoolmanDb,
        id: id(&format!(
            "spoolmandb:{}:{}:{}",
            row.manufacturer, row.material, row.name
        )),
        brand: row.manufacturer.clone(),
        material: row.material.clone(),
        product: row.material.clone(),
        name: row.name.clone(),
        words: matching::words(&[&row.material, &row.name], &row.manufacturer),
        hex: row.color_hex.as_deref().and_then(matching::hex),
        filament: Facts {
            density: row.density,
            nozzle: range(row.extruder_temp, row.extruder_temp_range),
            bed: range(row.bed_temp, row.bed_temp_range),
            ..Facts::default()
        },
        color: Shade {
            hexes: row
                .color_hexes
                .iter()
                .flatten()
                .filter_map(|hex| matching::hex(hex))
                .collect(),
            transmission_distance: row.transmission_distance,
            traits,
            ..Shade::default()
        },
        sizes: Vec::new(),
    }
}

pub(super) fn filamentcolors_offers(swatches: filamentcolors::Swatches) -> Vec<Offer> {
    swatches
        .swatches
        .into_iter()
        .filter(|swatch| swatch.published)
        .map(|swatch| {
            let brand = swatch.manufacturer.name;
            let product = swatch.filament_type.name;
            let hex = swatch.hex_color.as_deref().and_then(matching::hex);
            let lab = match (swatch.lab_l, swatch.lab_a, swatch.lab_b) {
                (Some(l), Some(a), Some(b)) => Some([l, a, b]),
                _ => None,
            };
            Offer {
                source: Source::FilamentColors,
                id: id(&format!("filamentcolors:{}", swatch.id)),
                words: matching::words(&[&product, &swatch.color_name], &brand),
                brand,
                material: product.clone(),
                product,
                name: swatch.color_name,
                hex: hex.clone(),
                filament: Facts::default(),
                color: Shade {
                    lab,
                    ral: swatch.closest_ral_1.map(|code| code.code),
                    pantone: swatch.closest_pms_1.map(|code| code.code),
                    measured: Some(Measured {
                        hex,
                        transmission_distance: swatch.td,
                        front_photo: swatch.image_front,
                        back_photo: swatch.image_back,
                        url: format!("https://filamentcolors.xyz/swatch/{}/", swatch.id),
                    }),
                    ..Shade::default()
                },
                sizes: Vec::new(),
            }
        })
        .collect()
}
