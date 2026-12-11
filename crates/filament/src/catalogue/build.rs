//! Gathers the snapshot's flat tables into one entry per filament.

use std::collections::BTreeSet;
use std::collections::HashMap;

use super::Brand;
use super::Catalogue;
use super::Colour;
use super::Drying;
use super::Family;
use super::Filament;
use super::Search;
use super::Size;
use super::SizeSummary;
use super::StoreLink;
use super::Temperatures;
use super::snapshot::Snapshot;
use super::snapshot::SourceFilament;
use super::snapshot::SourceSize;
use super::snapshot::Variant;

/// The snapshot's rows, looked up by the id another row refers to them by.
struct Tables<'a> {
    brands: HashMap<&'a str, &'a str>,
    variants: HashMap<&'a str, Vec<&'a Variant>>,
    sizes: HashMap<&'a str, Vec<&'a SourceSize>>,
    links: HashMap<&'a str, Vec<StoreLink>>,
}

pub(super) fn catalogue(snapshot: Snapshot) -> Catalogue {
    let tables = Tables::new(&snapshot);
    let mut filaments: Vec<Filament> = snapshot
        .filaments
        .iter()
        .filter_map(|source| filament(source, &tables))
        .collect();
    filaments.sort_by_cached_key(|filament| {
        (
            filament.brand.name.to_lowercase(),
            filament.name.to_lowercase(),
        )
    });
    let by_id = filaments
        .iter()
        .enumerate()
        .map(|(at, filament)| (filament.id.clone(), at))
        .collect();
    let by_colour = filaments
        .iter()
        .enumerate()
        .flat_map(|(at, filament)| {
            filament
                .colours
                .iter()
                .enumerate()
                .map(move |(colour_at, colour)| (colour.id.clone(), (at, colour_at)))
        })
        .collect();
    Catalogue {
        version: Some(snapshot.version),
        attribution: Some(snapshot.attribution.text),
        filaments,
        by_id,
        by_colour,
    }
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
    let variants = tables
        .variants
        .get(source.id.as_str())
        .map(Vec::as_slice)
        .unwrap_or_default();
    let colours: Vec<Colour> = variants
        .iter()
        .map(|variant| colour(variant, tables))
        .collect();
    let sizes = summary(&colours);
    let mut diameters: Vec<f64> = Vec::new();
    for size in &sizes {
        if !diameters.contains(&size.diameter) {
            diameters.push(size.diameter);
        }
    }
    diameters.sort_by(f64::total_cmp);
    let search = search(source, &brand, &colours);
    Some(Filament {
        id: source.id.clone(),
        brand,
        name: source.name.clone(),
        material: source.material.clone(),
        diameters,
        density: source.density,
        nozzle: temperatures(source.min_print_temperature, source.max_print_temperature),
        bed: temperatures(source.min_bed_temperature, source.max_bed_temperature),
        drying: (source.dry_temperature.is_some() || source.dry_time.is_some()).then_some(Drying {
            temperature: source.dry_temperature,
            hours: source.dry_time,
        }),
        data_sheet_url: source.data_sheet_url.clone(),
        discontinued: source.discontinued,
        colours,
        sizes,
        search,
    })
}

fn temperatures(min: Option<f64>, max: Option<f64>) -> Option<Temperatures> {
    (min.is_some() || max.is_some()).then_some(Temperatures { min, max })
}

fn colour(variant: &Variant, tables: &Tables) -> Colour {
    Colour {
        id: variant.id.clone(),
        name: variant.name.clone(),
        hex: variant.color_hex.clone(),
        hexes: variant.color_hexes.clone().unwrap_or_default(),
        transmission_distance: variant.transmission_distance,
        traits: variant
            .traits
            .iter()
            .flatten()
            .filter(|(_, set)| **set)
            .map(|(name, _)| name.clone())
            .collect(),
        discontinued: variant.discontinued,
        sizes: colour_sizes(variant, tables),
    }
}

/// The ways one colour is sold, each with the stores that link to it.
fn colour_sizes(variant: &Variant, tables: &Tables) -> Vec<Size> {
    let mut sizes = Vec::new();
    for source in tables.sizes.get(variant.id.as_str()).into_iter().flatten() {
        let (Some(weight), Some(diameter)) = (source.filament_weight, source.diameter) else {
            continue;
        };
        let offered = Size {
            weight,
            diameter,
            refill: source.is_refill(),
            empty_spool_weight: source.empty_spool_weight,
            barcode: source.barcode().map(str::to_string),
            stores: tables
                .links
                .get(source.id.as_str())
                .cloned()
                .unwrap_or_default(),
        };
        add(&mut sizes, &offered);
    }
    sizes
}

/// The filament's sizes across its colours, with every store that sells any colour of each.
fn summary(colours: &[Colour]) -> Vec<SizeSummary> {
    let mut sizes = Vec::new();
    for offered in colours.iter().flat_map(|colour| &colour.sizes) {
        add(&mut sizes, offered);
    }
    sizes
        .into_iter()
        .map(|size| SizeSummary {
            weight: size.weight,
            diameter: size.diameter,
            refill: size.refill,
            empty_spool_weight: size.empty_spool_weight,
            stores: size.stores.into_iter().map(|link| link.store).collect(),
        })
        .collect()
}

/// Adds a size to a list that keeps one entry per weight, diameter and refill, each store once,
/// ordered by diameter, then refill, then weight.
fn add(sizes: &mut Vec<Size>, offered: &Size) {
    let key = |size: &Size| (size.diameter, size.refill, size.weight);
    let at = match sizes.iter().position(|size| key(size) == key(offered)) {
        Some(at) => at,
        None => {
            let at = sizes.partition_point(|size| {
                size.diameter
                    .total_cmp(&offered.diameter)
                    .then(size.refill.cmp(&offered.refill))
                    .then(size.weight.total_cmp(&offered.weight))
                    .is_lt()
            });
            sizes.insert(
                at,
                Size {
                    weight: offered.weight,
                    diameter: offered.diameter,
                    refill: offered.refill,
                    empty_spool_weight: None,
                    barcode: None,
                    stores: Vec::new(),
                },
            );
            at
        }
    };
    let size = &mut sizes[at];
    size.empty_spool_weight = size.empty_spool_weight.or(offered.empty_spool_weight);
    if size.barcode.is_none() {
        size.barcode.clone_from(&offered.barcode);
    }
    for link in &offered.stores {
        if !size.stores.iter().any(|known| known.store == link.store) {
            size.stores.push(link.clone());
        }
    }
}

fn search(source: &SourceFilament, brand: &Brand, colours: &[Colour]) -> Search {
    let mut text = format!("{} {} {}", brand.name, source.name, source.material);
    let mut families = BTreeSet::new();
    let mut traits = BTreeSet::new();
    for colour in colours {
        text.push(' ');
        text.push_str(&colour.name);
        let hexes = colour.hex.iter().chain(&colour.hexes);
        families.extend(hexes.filter_map(|hex| Family::of(hex)));
        traits.extend(colour.traits.iter().map(|name| name.to_lowercase()));
    }
    Search {
        text: text.to_lowercase(),
        families,
        traits,
    }
}
