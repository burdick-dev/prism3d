//! Searching the catalogue: the overview its page opens with, and a page of filament cards that
//! match a search and filters.

use std::collections::HashMap;

use serde::Deserialize;
use serde::Serialize;

use super::Catalogue;
use super::Drying;
use super::Family;
use super::Filament;
use super::Owned;
use super::Temperatures;

/// Cards on a page unless the caller asks for another number.
pub const DEFAULT_LIMIT: usize = 48;
/// The most cards one page holds.
pub const MAX_LIMIT: usize = 200;
/// Swatches a card shows before it says how many more colours there are.
pub const SWATCHES: usize = 8;

/// What the catalogue page shows before any search: the counts in its header, the choices in
/// its filters, and the credit.
#[derive(Debug, Serialize)]
pub struct Overview<'a> {
    pub version: Option<&'a str>,
    pub attribution: Option<&'a str>,
    pub filament_count: usize,
    pub brand_count: usize,
    /// Most filaments first.
    pub materials: Vec<Facet>,
    /// Most filaments first.
    pub brands: Vec<Facet>,
    pub colours: [Family; 9],
}

/// One choice in a filter and how many filaments it has. For a material, `id` is its name.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Facet {
    pub id: String,
    pub name: String,
    pub count: usize,
}

/// A search and its filters. Every one given must match.
#[derive(Debug, Default, Deserialize)]
pub struct Query {
    /// Words that must each appear in the brand, name, material or a colour's name.
    pub q: Option<String>,
    /// A material's name, in any case.
    pub material: Option<String>,
    /// A brand's id.
    pub brand: Option<String>,
    /// At least one colour of this family.
    pub colour: Option<Family>,
    /// At least one colour with this trait, such as `silk`.
    #[serde(rename = "trait")]
    pub with_trait: Option<String>,
    /// Only what I own: filaments with at least one spool that is not archived.
    #[serde(default)]
    pub owned: bool,
    pub offset: Option<usize>,
    pub limit: Option<usize>,
}

#[derive(Debug, Serialize)]
pub struct Page<'a> {
    pub attribution: Option<&'a str>,
    /// Matching filaments in all.
    pub total: usize,
    pub offset: usize,
    pub filaments: Vec<Card<'a>>,
}

/// A filament as the catalogue's grid shows it.
#[derive(Debug, Serialize)]
pub struct Card<'a> {
    pub id: &'a str,
    pub brand: &'a str,
    pub name: &'a str,
    pub material: &'a str,
    pub diameters: &'a [f64],
    pub colour_count: usize,
    /// The first few colours' hexes.
    pub swatches: Vec<&'a str>,
    pub nozzle: Option<Temperatures>,
    pub bed: Option<Temperatures>,
    pub drying: Option<Drying>,
    pub discontinued: bool,
    /// Spools you own of any of its colours.
    pub owned: usize,
}

impl Catalogue {
    pub fn overview(&self) -> Overview<'_> {
        let mut materials: HashMap<&str, usize> = HashMap::new();
        let mut brands: HashMap<&str, (&str, usize)> = HashMap::new();
        for filament in &self.filaments {
            *materials.entry(&filament.material).or_default() += 1;
            brands
                .entry(&filament.brand.id)
                .or_insert((&filament.brand.name, 0))
                .1 += 1;
        }
        let brand_count = brands.len();
        Overview {
            version: self.version.as_deref(),
            attribution: self.attribution(),
            filament_count: self.filaments.len(),
            brand_count,
            materials: facets(
                materials
                    .into_iter()
                    .map(|(name, count)| (name, name, count)),
            ),
            brands: facets(
                brands
                    .into_iter()
                    .map(|(id, (name, count))| (id, name, count)),
            ),
            colours: Family::ALL,
        }
    }

    /// The filaments that match, with how many spools you own of each.
    pub fn search(&self, query: &Query, owned: &Owned) -> Page<'_> {
        let words: Vec<String> = query
            .q
            .iter()
            .flat_map(|q| q.split_whitespace())
            .map(str::to_lowercase)
            .collect();
        let matching: Vec<(&Filament, usize)> = self
            .filaments
            .iter()
            .filter(|filament| matches(filament, query, &words))
            .map(|filament| (filament, owned_of(filament, owned)))
            .filter(|&(_, count)| !query.owned || count > 0)
            .collect();
        let offset = query.offset.unwrap_or(0);
        let limit = query.limit.unwrap_or(DEFAULT_LIMIT).min(MAX_LIMIT);
        Page {
            attribution: self.attribution(),
            total: matching.len(),
            offset,
            filaments: matching
                .into_iter()
                .skip(offset)
                .take(limit)
                .map(|(filament, owned)| card(filament, owned))
                .collect(),
        }
    }
}

/// Spools owned of any colour of the filament.
pub(super) fn owned_of(filament: &Filament, owned: &Owned) -> usize {
    filament
        .colours
        .iter()
        .filter_map(|colour| owned.get(&colour.id))
        .sum()
}

fn facets<'a>(counts: impl Iterator<Item = (&'a str, &'a str, usize)>) -> Vec<Facet> {
    let mut facets: Vec<Facet> = counts
        .map(|(id, name, count)| Facet {
            id: id.to_string(),
            name: name.to_string(),
            count,
        })
        .collect();
    facets.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.name.cmp(&b.name)));
    facets
}

fn matches(filament: &Filament, query: &Query, words: &[String]) -> bool {
    let search = &filament.search;
    words.iter().all(|word| search.text.contains(word.as_str()))
        && query
            .material
            .as_ref()
            .is_none_or(|material| filament.material.eq_ignore_ascii_case(material))
        && query
            .brand
            .as_ref()
            .is_none_or(|brand| filament.brand.id == *brand)
        && query
            .colour
            .is_none_or(|family| search.families.contains(&family))
        && query
            .with_trait
            .as_ref()
            .is_none_or(|with_trait| search.traits.contains(&with_trait.to_lowercase()))
}

fn card(filament: &Filament, owned: usize) -> Card<'_> {
    Card {
        id: &filament.id,
        brand: &filament.brand.name,
        name: &filament.name,
        material: &filament.material,
        diameters: &filament.diameters,
        colour_count: filament.colours.len(),
        swatches: filament
            .colours
            .iter()
            .filter_map(|colour| colour.hex.as_deref())
            .take(SWATCHES)
            .collect(),
        nozzle: filament.nozzle,
        bed: filament.bed,
        drying: filament.drying,
        discontinued: filament.discontinued,
        owned,
    }
}
