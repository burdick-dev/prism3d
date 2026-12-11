//! Builds the catalog: the Open Filament Database's filaments with the other catalogs merged in and
//! makers' data sheets over them, then summed up and indexed.

use std::collections::BTreeSet;
use std::collections::HashMap;

use super::Brand;
use super::Catalog;
use super::Color;
use super::Drying;
use super::Family;
use super::Filament;
use super::Search;
use super::Size;
use super::SizeSummary;
use super::Source;
use super::Sources;
use super::Spool;
use super::datasheets;
use super::merge;
use super::ofdb;
use super::snapshot::Snapshot;

const OFDB: Source = Source::OpenFilamentDatabase;

pub(super) fn catalog(
    snapshot: Snapshot,
    parts: merge::Parts,
    sheets: Option<datasheets::Published>,
) -> Catalog {
    let mut filaments = ofdb::filaments(&snapshot);
    let mut used = merge::merge(&mut filaments, parts);
    // The open catalogs fill what they can first; a maker's sheet then replaces what it states.
    let strays = match sheets {
        Some(sheets) => {
            let (taken, strays) = datasheets::apply(&mut filaments, sheets);
            if taken {
                used.insert(Source::MakerDataSheet);
            }
            strays
        }
        None => Vec::new(),
    };
    for filament in &mut filaments {
        finish(filament);
    }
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
    let by_color = color_index(&filaments);
    Catalog {
        version: Some(snapshot.version),
        attribution: Some(attribution(&used)),
        filaments,
        by_id,
        by_color,
        strays,
    }
}

/// Every color by its id, then by the other catalogs' ids for it. An id names one color: colors
/// claim their ids in the order their catalogs win, so another catalog's record can never take
/// over an id a spool already points at, and an alias never hides a color's own id.
fn color_index(filaments: &[Filament]) -> HashMap<String, (usize, usize)> {
    let mut places: Vec<(&Color, (usize, usize))> = filaments
        .iter()
        .enumerate()
        .flat_map(|(at, filament)| {
            filament
                .colors
                .iter()
                .enumerate()
                .map(move |(color_at, color)| (color, (at, color_at)))
        })
        .collect();
    places.sort_by_key(|(color, _)| color.origin);
    let mut index = HashMap::new();
    for (color, place) in &places {
        index.entry(color.id.clone()).or_insert(*place);
    }
    for (color, place) in &places {
        for alias in &color.aliases {
            index.entry(alias.clone()).or_insert(*place);
        }
    }
    index
}

/// The credit for every source the catalog took something from, in the order the app's footer
/// names them.
fn attribution(used: &BTreeSet<Source>) -> String {
    let order = [
        OFDB,
        Source::MakerDataSheet,
        Source::OpenPrintTag,
        Source::FilamentColors,
    ];
    let credits: Vec<&str> = order
        .iter()
        .filter(|source| **source == OFDB || used.contains(source))
        .map(|source| source.credit())
        .collect();
    let list = match credits.as_slice() {
        [only] => (*only).to_string(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
        [] => String::new(),
    };
    format!(
        "Catalog data from {list}. Each value names the catalog it came from. Wrong color or \
         setting? Correct it at that catalog."
    )
}

impl Filament {
    /// A filament with nothing known about it yet but its name.
    pub(super) fn empty(
        id: String,
        origin: Source,
        brand: Brand,
        name: &str,
        material: &str,
    ) -> Self {
        Self {
            id,
            origin,
            brand,
            name: name.to_string(),
            material: material.to_string(),
            diameters: Vec::new(),
            diameter_tolerance: None,
            density: None,
            nozzle: None,
            bed: None,
            chamber: None,
            drying: None,
            fan: None,
            max_flow: None,
            print_speed: None,
            enclosure: None,
            min_nozzle: None,
            shore_hardness: None,
            data_sheet_url: None,
            safety_sheet_url: None,
            datasheet: Vec::new(),
            discontinued: false,
            sources: Sources::default(),
            colors: Vec::new(),
            sizes: Vec::new(),
            search: Search::default(),
        }
    }
}

impl Drying {
    pub(super) fn of(temperature: Option<f64>, hours: Option<f64>) -> Option<Self> {
        (temperature.is_some() || hours.is_some()).then_some(Self { temperature, hours })
    }
}

impl Color {
    /// A color with nothing known about it yet but its name.
    pub(super) fn empty(id: String, origin: Source, name: &str) -> Self {
        Self {
            id,
            origin,
            name: name.to_string(),
            hex: None,
            hexes: Vec::new(),
            transmission_distance: None,
            lab: None,
            ral: None,
            pantone: None,
            traits: Vec::new(),
            measured: None,
            discontinued: false,
            sizes: Vec::new(),
            sources: Sources::default(),
            aliases: Vec::new(),
        }
    }

    /// Records another catalog's id for this color.
    pub(super) fn alias(&mut self, id: &str) {
        if id != self.id && !self.aliases.iter().any(|known| known == id) {
            self.aliases.push(id.to_string());
        }
    }
}

impl Size {
    pub(super) fn new(weight: f64, diameter: f64, refill: bool) -> Self {
        Self {
            weight,
            diameter,
            refill,
            empty_spool_weight: None,
            barcode: None,
            sku: None,
            spool: None,
            stores: Vec::new(),
            sources: Sources::default(),
        }
    }

    /// Takes what a catalog knows about this size into the values not yet known.
    pub(super) fn offer(
        &mut self,
        source: Source,
        empty_spool_weight: Option<f64>,
        barcode: Option<String>,
        sku: Option<String>,
        spool: Option<Spool>,
    ) {
        let sources = &mut self.sources;
        sources.fill(
            "empty_spool_weight",
            &mut self.empty_spool_weight,
            empty_spool_weight,
            source,
        );
        sources.fill("barcode", &mut self.barcode, barcode, source);
        sources.fill("sku", &mut self.sku, sku, source);
        sources.fill("spool", &mut self.spool, spool, source);
    }
}

/// The sums a filament shows that come from its colors, and what search compares against.
fn finish(filament: &mut Filament) {
    filament.sizes = summary(&filament.colors);
    let mut diameters: Vec<f64> = Vec::new();
    for size in &filament.sizes {
        if !diameters.contains(&size.diameter) {
            diameters.push(size.diameter);
        }
    }
    diameters.sort_by(f64::total_cmp);
    filament.diameters = diameters;
    filament.search = search(filament);
}

/// The filament's sizes across its colors, with every store that sells any color of each.
fn summary(colors: &[Color]) -> Vec<SizeSummary> {
    let mut sizes = Vec::new();
    for offered in colors.iter().flat_map(|color| &color.sizes) {
        add(&mut sizes, offered);
    }
    sizes
        .into_iter()
        .map(|size| {
            let mut sources = Sources::default();
            for field in ["empty_spool_weight", "spool"] {
                if let Some(source) = size.sources.get(field) {
                    sources.set(field, source);
                }
            }
            SizeSummary {
                weight: size.weight,
                diameter: size.diameter,
                refill: size.refill,
                empty_spool_weight: size.empty_spool_weight,
                spool: size.spool,
                stores: size.stores.into_iter().map(|link| link.store).collect(),
                sources,
            }
        })
        .collect()
}

/// Adds a size to a list that keeps one entry per weight, diameter and refill, each store once,
/// ordered by diameter, then refill, then weight. A value already known is kept unless the offer's
/// catalog wins over the one it came from, so a filament's sizes follow source order whatever
/// order its colors come in.
pub(super) fn add(sizes: &mut Vec<Size>, offered: &Size) {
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
                Size::new(offered.weight, offered.diameter, offered.refill),
            );
            at
        }
    };
    let size = &mut sizes[at];
    let source = |field| offered.sources.get(field);
    if let Some(from) = source("empty_spool_weight") {
        let weight = offered.empty_spool_weight;
        size.sources.prefer(
            "empty_spool_weight",
            &mut size.empty_spool_weight,
            weight,
            from,
        );
    }
    if let Some(from) = source("barcode") {
        size.sources
            .prefer("barcode", &mut size.barcode, offered.barcode.clone(), from);
    }
    if let Some(from) = source("sku") {
        size.sources
            .prefer("sku", &mut size.sku, offered.sku.clone(), from);
    }
    if let Some(from) = source("spool") {
        size.sources
            .prefer("spool", &mut size.spool, offered.spool, from);
    }
    for link in &offered.stores {
        if !size.stores.iter().any(|known| known.store == link.store) {
            size.stores.push(link.clone());
        }
    }
}

fn search(filament: &Filament) -> Search {
    let mut text = format!(
        "{} {} {}",
        filament.brand.name, filament.name, filament.material
    );
    let mut families = BTreeSet::new();
    let mut traits = BTreeSet::new();
    for color in &filament.colors {
        text.push(' ');
        text.push_str(&color.name);
        let hexes = color.hex.iter().chain(&color.hexes);
        families.extend(hexes.filter_map(|hex| Family::of(hex)));
        traits.extend(color.traits.iter().map(|name| name.to_lowercase()));
    }
    Search {
        text: text.to_lowercase(),
        families,
        traits,
    }
}
