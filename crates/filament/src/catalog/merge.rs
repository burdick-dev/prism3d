//! Merges OpenPrintTag, SpoolmanDB and FilamentColors.xyz into the Open Filament Database's
//! filaments (ADR 0016).
//!
//! Each other catalog is read as a list of offers (see `offers`). Catalogs are merged in the order
//! they win. An offer that matches a color
//! already in the catalog fills that color's and its filament's missing values. One that matches
//! nothing is added as a new color, to the filament its name belongs to, or to a new filament.

use std::collections::BTreeSet;
use std::collections::HashMap;

use super::Brand;
use super::Color;
use super::Filament;
use super::Source;
use super::build;
use super::filamentcolors;
use super::matching;
use super::matching::Words;
use super::offers::Offer;
use super::offers::filamentcolors_offers;
use super::offers::id;
use super::offers::openprinttag_offers;
use super::offers::spoolmandb_offers;
use super::openprinttag;
use super::spoolmandb;

/// The catalogs to merge in. Any can be missing.
#[derive(Debug, Default)]
pub(crate) struct Parts {
    pub openprinttag: Option<openprinttag::Database>,
    pub spoolmandb: Option<Vec<spoolmandb::Row>>,
    pub filamentcolors: Option<filamentcolors::Swatches>,
}

/// Merges every part into `filaments`, and answers which sources gave something.
pub(super) fn merge(filaments: &mut Vec<Filament>, parts: Parts) -> BTreeSet<Source> {
    let mut index = Index::new(filaments);
    let mut used = BTreeSet::new();
    let offers = [
        parts.openprinttag.map(openprinttag_offers),
        parts.spoolmandb.map(spoolmandb_offers),
        parts.filamentcolors.map(filamentcolors_offers),
    ];
    for offer in offers.into_iter().flatten().flatten() {
        let source = offer.source;
        if index.take(filaments, offer) {
            used.insert(source);
        }
    }
    used
}

/// A color the catalog has, as it is matched.
#[derive(Debug)]
struct Known {
    filament: usize,
    color: usize,
    words: Words,
    hex: Option<String>,
}

/// A brand's filaments and colors, as they are matched.
#[derive(Debug)]
struct Shelf {
    brand: Brand,
    /// Each filament's place and the words of its name and material.
    filaments: Vec<(usize, Words)>,
    colors: Vec<Known>,
}

/// Every brand in the catalog, by its compared name.
#[derive(Debug)]
struct Index {
    brands: HashMap<String, Shelf>,
}

impl Index {
    fn new(filaments: &[Filament]) -> Self {
        let mut index = Self {
            brands: HashMap::new(),
        };
        for (at, filament) in filaments.iter().enumerate() {
            index.shelve(at, filament);
            for color_at in 0..filament.colors.len() {
                index.know(filaments, at, color_at);
            }
        }
        index
    }

    fn shelf(&mut self, brand: &Brand) -> &mut Shelf {
        self.brands
            .entry(matching::brand_key(&brand.name))
            .or_insert_with(|| Shelf {
                brand: brand.clone(),
                filaments: Vec::new(),
                colors: Vec::new(),
            })
    }

    fn shelve(&mut self, at: usize, filament: &Filament) {
        let words = matching::words(&[&filament.name, &filament.material], &filament.brand.name);
        self.shelf(&filament.brand).filaments.push((at, words));
    }

    fn know(&mut self, filaments: &[Filament], at: usize, color_at: usize) {
        let filament = &filaments[at];
        let color = &filament.colors[color_at];
        let words = matching::words(
            &[&filament.name, &filament.material, &color.name],
            &filament.brand.name,
        );
        let hex = color.hex.clone();
        self.shelf(&filament.brand).colors.push(Known {
            filament: at,
            color: color_at,
            words,
            hex,
        });
    }

    /// Takes one offer in. Answers whether it gave the catalog anything.
    fn take(&mut self, filaments: &mut Vec<Filament>, offer: Offer) -> bool {
        let key = matching::brand_key(&offer.brand);
        if key.is_empty() || offer.words.is_empty() {
            return false;
        }
        let found = self.find(&key, &offer);
        let Some((at, color_at)) = found.or_else(|| self.add(filaments, &key, &offer)) else {
            return false;
        };
        give(&mut filaments[at], color_at, offer);
        // The offer can give a color its first hex; later offers are matched against it.
        let hex = filaments[at].colors[color_at].hex.clone();
        if let Some(known) = self.brands.get_mut(&key).and_then(|shelf| {
            shelf
                .colors
                .iter_mut()
                .find(|known| (known.filament, known.color) == (at, color_at))
        }) {
            known.hex = hex;
        }
        true
    }

    /// The color an offer is: the same words, or one's words within the other's and a close hex.
    /// The closest hex wins among several.
    fn find(&self, key: &str, offer: &Offer) -> Option<(usize, usize)> {
        let shelf = self.brands.get(key)?;
        let distance = |known: &Known| match (&known.hex, &offer.hex) {
            (Some(a), Some(b)) => matching::distance(a, b),
            _ => None,
        };
        let same = shelf
            .colors
            .iter()
            .filter(|known| known.words == offer.words)
            .min_by_key(|known| distance(known).unwrap_or(u32::MAX));
        let near = || {
            shelf
                .colors
                .iter()
                .filter(|known| {
                    known.words.is_subset(&offer.words) || offer.words.is_subset(&known.words)
                })
                .filter_map(|known| Some((distance(known)?, known)))
                .filter(|(distance, _)| *distance < matching::CLOSE)
                .min_by_key(|(distance, _)| *distance)
                .map(|(_, known)| known)
        };
        same.or_else(near)
            .map(|known| (known.filament, known.color))
    }

    /// Adds the offer as a new color: to the brand's filament whose name's words it has the most
    /// of, or to a new filament named for its product. An offer that names no product and fits
    /// no filament is left out.
    fn add(
        &mut self,
        filaments: &mut Vec<Filament>,
        key: &str,
        offer: &Offer,
    ) -> Option<(usize, usize)> {
        let home = self.brands.get(key).and_then(|shelf| {
            shelf
                .filaments
                .iter()
                .filter(|(_, words)| !words.is_empty() && words.is_subset(&offer.words))
                .max_by_key(|(_, words)| words.len())
                .map(|(at, _)| *at)
        });
        let product = matching::words(&[&offer.product, &offer.material], &offer.brand);
        if home.is_none() && product.is_empty() {
            return None;
        }
        let at = home.unwrap_or_else(|| {
            let brand = self.brands.get(key).map_or_else(
                || Brand {
                    id: id(&format!("brand:{key}")),
                    name: offer.brand.clone(),
                },
                |shelf| shelf.brand.clone(),
            );
            let name = product.iter().cloned().collect::<Vec<_>>().join(" ");
            let filament = Filament::empty(
                id(&format!("filament:{key}:{name}")),
                offer.source,
                brand,
                &offer.product,
                &offer.material,
            );
            filaments.push(filament);
            let at = filaments.len() - 1;
            self.shelve(at, &filaments[at]);
            at
        });
        let filament = &mut filaments[at];
        let own = matching::words(&[&filament.name, &filament.material], &filament.brand.name);
        let name = color_name(&offer.name, &own);
        let mut color = Color::empty(offer.id.clone(), offer.source, &name);
        color
            .sources
            .fill("hex", &mut color.hex, offer.hex.clone(), offer.source);
        filament.colors.push(color);
        let color_at = filament.colors.len() - 1;
        self.know(filaments, at, color_at);
        Some((at, color_at))
    }
}

/// The color's name without the words its filament's name already says, such as "Matte Black"
/// in "PLA Matte" becoming "Black". The whole name when nothing would be left.
fn color_name(name: &str, filament: &Words) -> String {
    let kept: Vec<&str> = name
        .split_whitespace()
        .filter(|word| {
            let words = matching::words(&[word], "");
            words.is_empty() || !words.is_subset(filament)
        })
        .collect();
    if kept.is_empty() {
        name.to_string()
    } else {
        kept.join(" ")
    }
}

/// Fills a color's and its filament's missing values from an offer.
fn give(filament: &mut Filament, color_at: usize, offer: Offer) {
    let from = offer.source;
    let facts = offer.filament;
    let sources = &mut filament.sources;
    sources.fill("density", &mut filament.density, facts.density, from);
    let tolerance = facts.diameter_tolerance;
    sources.fill(
        "diameter_tolerance",
        &mut filament.diameter_tolerance,
        tolerance,
        from,
    );
    sources.fill("nozzle", &mut filament.nozzle, facts.nozzle, from);
    sources.fill("bed", &mut filament.bed, facts.bed, from);
    sources.fill("chamber", &mut filament.chamber, facts.chamber, from);
    sources.fill("drying", &mut filament.drying, facts.drying, from);
    sources.fill(
        "shore_hardness",
        &mut filament.shore_hardness,
        facts.shore_hardness,
        from,
    );
    let color = &mut filament.colors[color_at];
    color.alias(&offer.id);
    let shade = offer.color;
    let sources = &mut color.sources;
    sources.fill("hex", &mut color.hex, offer.hex, from);
    sources.fill_list("hexes", &mut color.hexes, shade.hexes, from);
    let distance = shade.transmission_distance;
    sources.fill(
        "transmission_distance",
        &mut color.transmission_distance,
        distance,
        from,
    );
    sources.fill("lab", &mut color.lab, shade.lab, from);
    sources.fill("ral", &mut color.ral, shade.ral, from);
    sources.fill("pantone", &mut color.pantone, shade.pantone, from);
    sources.fill_list("traits", &mut color.traits, shade.traits, from);
    sources.fill("measured", &mut color.measured, shade.measured, from);
    for size in &offer.sizes {
        build::add(&mut color.sizes, size);
    }
}
