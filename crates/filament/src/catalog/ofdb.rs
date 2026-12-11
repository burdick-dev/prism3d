//! Gathers the Open Filament Database snapshot's flat tables into one entry per filament.

use std::collections::HashMap;

use super::Brand;
use super::Color;
use super::Drying;
use super::Filament;
use super::Hardness;
use super::Measurement;
use super::Range;
use super::Size;
use super::Source;
use super::Spool;
use super::StoreLink;
use super::build;
use super::matching;
use super::snapshot::Mechanical;
use super::snapshot::Snapshot;
use super::snapshot::SourceFilament;
use super::snapshot::SourceSize;
use super::snapshot::Variant;

const OFDB: Source = Source::OpenFilamentDatabase;

/// Every filament in the snapshot whose brand it also has.
pub(super) fn filaments(snapshot: &Snapshot) -> Vec<Filament> {
    let tables = Tables::new(snapshot);
    snapshot
        .filaments
        .iter()
        .filter_map(|source| filament(source, &tables))
        .collect()
}

/// The snapshot's rows, looked up by the id another row refers to them by.
struct Tables<'a> {
    brands: HashMap<&'a str, &'a str>,
    variants: HashMap<&'a str, Vec<&'a Variant>>,
    sizes: HashMap<&'a str, Vec<&'a SourceSize>>,
    links: HashMap<&'a str, Vec<StoreLink>>,
}

impl<'a> Tables<'a> {
    fn new(snapshot: &'a Snapshot) -> Self {
        let stores: HashMap<&str, &str> = snapshot
            .stores
            .iter()
            .map(|store| (store.id.as_str(), store.name.as_str()))
            .collect();
        let mut links: HashMap<&str, Vec<StoreLink>> = HashMap::new();
        for link in &snapshot.purchase_links {
            if let Some(store) = stores.get(link.store_id.as_str()) {
                links
                    .entry(link.size_id.as_str())
                    .or_default()
                    .push(StoreLink {
                        store: (*store).to_string(),
                        url: link.url.clone(),
                    });
            }
        }
        let mut variants: HashMap<&str, Vec<&Variant>> = HashMap::new();
        for variant in &snapshot.variants {
            variants
                .entry(variant.filament_id.as_str())
                .or_default()
                .push(variant);
        }
        let mut sizes: HashMap<&str, Vec<&SourceSize>> = HashMap::new();
        for size in &snapshot.sizes {
            sizes
                .entry(size.variant_id.as_str())
                .or_default()
                .push(size);
        }
        Self {
            brands: snapshot
                .brands
                .iter()
                .map(|brand| (brand.id.as_str(), brand.name.as_str()))
                .collect(),
            variants,
            sizes,
            links,
        }
    }
}

/// A filament whose brand is missing from the snapshot is left out: it could not be shown.
fn filament(source: &SourceFilament, tables: &Tables) -> Option<Filament> {
    let brand = Brand {
        id: source.brand_id.clone(),
        name: (*tables.brands.get(source.brand_id.as_str())?).to_string(),
    };
    let colors: Vec<Color> = tables
        .variants
        .get(source.id.as_str())
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .map(|variant| color(variant, tables))
        .collect();
    let mut filament = Filament::empty(
        source.id.clone(),
        OFDB,
        brand,
        &source.name,
        &source.material,
    );
    filament.colors = colors;
    filament.discontinued = source.discontinued;
    print_settings(&mut filament, source);
    material(&mut filament, source);
    Some(filament)
}

/// How to print and dry it.
fn print_settings(filament: &mut Filament, source: &SourceFilament) {
    let sources = &mut filament.sources;
    let nozzle = Range::of(source.min_print_temperature, source.max_print_temperature);
    sources.fill("nozzle", &mut filament.nozzle, nozzle, OFDB);
    let bed = Range::of(source.min_bed_temperature, source.max_bed_temperature);
    sources.fill("bed", &mut filament.bed, bed, OFDB);
    let chamber = Range::of(
        source
            .min_chamber_temperature
            .or(source.chamber_temperature),
        source
            .max_chamber_temperature
            .or(source.chamber_temperature),
    );
    sources.fill("chamber", &mut filament.chamber, chamber, OFDB);
    let drying = Drying::of(source.dry_temperature, source.dry_time);
    sources.fill("drying", &mut filament.drying, drying, OFDB);
    let fan = Range::of(source.min_fan_speed, source.max_fan_speed);
    sources.fill("fan", &mut filament.fan, fan, OFDB);
    sources.fill(
        "max_flow",
        &mut filament.max_flow,
        source.max_volumetric_speed,
        OFDB,
    );
    let speed = Range::of(source.min_print_speed, source.max_print_speed);
    sources.fill("print_speed", &mut filament.print_speed, speed, OFDB);
    sources.fill(
        "enclosure",
        &mut filament.enclosure,
        source.enclosure.clone(),
        OFDB,
    );
    sources.fill(
        "min_nozzle",
        &mut filament.min_nozzle,
        source.min_nozzle_diameter,
        OFDB,
    );
}

/// What it is made of, and its data and safety sheets.
fn material(filament: &mut Filament, source: &SourceFilament) {
    let sources = &mut filament.sources;
    sources.fill("density", &mut filament.density, source.density, OFDB);
    sources.fill(
        "diameter_tolerance",
        &mut filament.diameter_tolerance,
        source.diameter_tolerance,
        OFDB,
    );
    let hardness = Hardness::of(source.shore_hardness_a, source.shore_hardness_d);
    sources.fill(
        "shore_hardness",
        &mut filament.shore_hardness,
        hardness,
        OFDB,
    );
    sources.fill(
        "data_sheet_url",
        &mut filament.data_sheet_url,
        source.data_sheet_url.clone(),
        OFDB,
    );
    sources.fill(
        "safety_sheet_url",
        &mut filament.safety_sheet_url,
        source.safety_sheet_url.clone(),
        OFDB,
    );
    let datasheet = source
        .mechanical
        .iter()
        .filter(|result| printed(result))
        .map(|result| Measurement {
            property: result.property.clone(),
            direction: result
                .direction
                .clone()
                .filter(|direction| direction != "unknown"),
            value: result.value,
            plus_minus: result.plus_minus,
            unit: result.unit.clone(),
            standard: result.standard.clone(),
            source: OFDB,
        })
        .collect();
    sources.fill_list("datasheet", &mut filament.datasheet, datasheet, OFDB);
}

/// Whether a result is kept: one measured on printed test pieces, or a property of the plastic
/// itself, which no test piece changes. A result from molded pieces overstates a printed part.
fn printed(result: &Mechanical) -> bool {
    const MATERIAL: [&str; 6] = [
        "density",
        "melt_flow_rate",
        "glass_transition",
        "crystallization_temperature",
        "melting_temperature",
        "water_absorption",
    ];
    MATERIAL.contains(&result.property.as_str())
        || result
            .specimen
            .as_ref()
            .and_then(|specimen| specimen.process.as_deref())
            == Some("printed")
}

fn color(variant: &Variant, tables: &Tables) -> Color {
    let mut color = Color::empty(variant.id.clone(), OFDB, &variant.name);
    color.discontinued = variant.discontinued;
    color.sizes = color_sizes(variant, tables);
    let sources = &mut color.sources;
    let hex = variant.color_hex.as_deref().and_then(matching::hex);
    sources.fill("hex", &mut color.hex, hex, OFDB);
    let hexes = variant
        .color_hexes
        .iter()
        .flatten()
        .filter_map(|hex| matching::hex(hex))
        .collect();
    sources.fill_list("hexes", &mut color.hexes, hexes, OFDB);
    sources.fill(
        "transmission_distance",
        &mut color.transmission_distance,
        variant.transmission_distance,
        OFDB,
    );
    let standard = |name: &str| {
        variant
            .color_standards
            .as_ref()
            .and_then(|standards| standards.get(name))
            .cloned()
    };
    sources.fill("ral", &mut color.ral, standard("ral"), OFDB);
    sources.fill("pantone", &mut color.pantone, standard("pantone"), OFDB);
    let traits = variant
        .traits
        .iter()
        .flatten()
        .filter(|(_, set)| **set)
        .map(|(name, _)| name.clone())
        .collect();
    sources.fill_list("traits", &mut color.traits, traits, OFDB);
    color
}

/// The ways one color is sold, each with the stores that link to it.
fn color_sizes(variant: &Variant, tables: &Tables) -> Vec<Size> {
    let mut sizes = Vec::new();
    for source in tables.sizes.get(variant.id.as_str()).into_iter().flatten() {
        let (Some(weight), Some(diameter)) = (source.filament_weight, source.diameter) else {
            continue;
        };
        let mut offered = Size::new(weight, diameter, source.is_refill());
        offered.stores = tables
            .links
            .get(source.id.as_str())
            .cloned()
            .unwrap_or_default();
        let spool = match (
            source.container_outer_diameter,
            source.container_width,
            source.container_hole_diameter,
        ) {
            (Some(outer_diameter), Some(width), Some(hole_diameter)) => Some(Spool {
                outer_diameter,
                width,
                hole_diameter,
            }),
            _ => None,
        };
        offered.offer(
            OFDB,
            source.empty_spool_weight,
            source.barcode().map(str::to_string),
            source.article_number.clone(),
            spool,
        );
        build::add(&mut sizes, &offered);
    }
    sizes
}
