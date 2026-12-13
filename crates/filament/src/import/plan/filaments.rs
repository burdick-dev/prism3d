//! Step 2, Filaments: the file's spools grouped into filaments, each matched to the catalog.
//!
//! Spools are the same filament when the file gives them the same filament id (3D Filament
//! Profiles' `filament_id`, Spoolman's `filament.id`). Without one, when their brand, product,
//! color name and maker's color code are the same, with case and spaces ignored.
//!
//! A filament is matched by its first spool. A maker's color code that the catalog sells exactly
//! one color of the brand under matches that color. Otherwise the catalog's own matcher
//! ([`Catalog::ranked_colors`]) decides: one color with the same words is a match, and any other
//! colors it finds are close matches to choose from. With none, the filament is looked for by its
//! brand, material and product, so a custom spool can start from it.

use serde::Serialize;

use crate::catalog::Catalog;
use crate::catalog::ColorChoice;
use crate::catalog::Error;
use crate::catalog::Named;
use crate::catalog::Ranked;
use crate::import::ImportedSpool;

/// The most close matches listed for one filament.
const MAX_CHOICES: usize = 10;

/// Spools of one filament, by their place in the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Group {
    pub key: String,
    pub members: Vec<usize>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Filament {
    /// Names the filament from one preview to the next of the same file, for a person's choices.
    pub key: String,
    pub brand: Option<String>,
    pub product: Option<String>,
    pub material: Option<String>,
    pub color_name: Option<String>,
    pub maker_color_code: Option<String>,
    pub hexes: Vec<String>,
    pub spools: usize,
    /// Its spools' ids in the file.
    pub source_ids: Vec<String>,
    #[serde(rename = "match")]
    pub found: Match,
}

/// What the catalog has for a filament.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Match {
    /// One catalog color, confidently.
    Matched { color: ColorChoice, by: By },
    /// Close matches for the person to choose from, best first.
    Choose { colors: Vec<ColorChoice> },
    /// The catalog has the filament but not this color: a custom spool starting from it.
    FilamentOnly { filament_id: String },
    /// Neither: a custom spool.
    NotInCatalog,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum By {
    /// The maker's color code, as a size's SKU.
    MakerCode,
    /// Brand, material, product and color name.
    Names,
}

/// The spools `include` lets in, grouped by filament in the order the file first lists each.
pub(super) fn groups(spools: &[ImportedSpool], include: impl Fn(usize) -> bool) -> Vec<Group> {
    let mut groups: Vec<Group> = Vec::new();
    for (at, spool) in spools.iter().enumerate().filter(|(at, _)| include(*at)) {
        let key = key(spool);
        match groups.iter_mut().find(|group| group.key == key) {
            Some(group) => group.members.push(at),
            None => groups.push(Group {
                key,
                members: vec![at],
            }),
        }
    }
    groups
}

fn key(spool: &ImportedSpool) -> String {
    match &spool.filament_source_id {
        Some(id) => format!("file:{id}"),
        None => format!(
            "name:{}|{}|{}|{}",
            squashed(spool.brand.as_deref()),
            squashed(spool.product.as_deref()),
            squashed(spool.color_name.as_deref()),
            squashed(spool.maker_color_code.as_deref()),
        ),
    }
}

/// Text as names are compared here: lower case, without spaces.
pub(crate) fn squashed(text: Option<&str>) -> String {
    text.unwrap_or_default()
        .chars()
        .filter(|c| !c.is_whitespace())
        .flat_map(char::to_lowercase)
        .collect()
}

pub(super) fn matched(
    spools: &[ImportedSpool],
    groups: &[Group],
    catalog: &Catalog,
) -> Result<Vec<Filament>, Error> {
    groups
        .iter()
        .map(|group| {
            let first = &spools[group.members[0]];
            Ok(Filament {
                key: group.key.clone(),
                brand: first.brand.clone(),
                product: first.product.clone(),
                material: first.material.clone(),
                color_name: first.color_name.clone(),
                maker_color_code: first.maker_color_code.clone(),
                hexes: first.hexes.clone(),
                spools: group.members.len(),
                source_ids: group
                    .members
                    .iter()
                    .map(|at| spools[*at].source_id.clone())
                    .collect(),
                found: found(catalog, first)?,
            })
        })
        .collect()
}

fn found(catalog: &Catalog, spool: &ImportedSpool) -> Result<Match, Error> {
    if let Some(found) = by_code(catalog, spool)? {
        return Ok(found);
    }
    let named = named(spool);
    let ranked = catalog.ranked_colors(named)?;
    match by_names(catalog, &ranked)? {
        Some(found) => Ok(found),
        None => custom(catalog, named),
    }
}

/// The spool as the catalog matcher reads it, with a blank for each name it lacks.
fn named(spool: &ImportedSpool) -> Named<'_> {
    Named {
        brand: spool.brand.as_deref().unwrap_or_default(),
        material: spool.material.as_deref().unwrap_or_default(),
        product: spool.product.as_deref().unwrap_or_default(),
        color: spool.color_name.as_deref().unwrap_or_default(),
        hex: spool.hexes.first().map(String::as_str),
    }
}

/// The one color of the spool's brand sold under its maker's color code, if exactly one is.
fn by_code(catalog: &Catalog, spool: &ImportedSpool) -> Result<Option<Match>, Error> {
    let Some(code) = &spool.maker_color_code else {
        return Ok(None);
    };
    let brand = spool.brand.as_deref().unwrap_or_default();
    let color = match catalog.colors_with_code(brand, code)?.as_slice() {
        [id] => catalog.color_choice(id)?,
        _ => None,
    };
    Ok(color.map(|color| Match::Matched {
        color,
        by: By::MakerCode,
    }))
}

/// The one color with the spool's words, else the matcher's colors to choose from, else `None`.
fn by_names(catalog: &Catalog, ranked: &[Ranked]) -> Result<Option<Match>, Error> {
    if let Some(color) = only_same_words(catalog, ranked)? {
        return Ok(Some(Match::Matched {
            color,
            by: By::Names,
        }));
    }
    let colors = choices(catalog, ranked)?;
    Ok((!colors.is_empty()).then_some(Match::Choose { colors }))
}

fn only_same_words(catalog: &Catalog, ranked: &[Ranked]) -> Result<Option<ColorChoice>, Error> {
    let same: Vec<&Ranked> = ranked.iter().filter(|r| r.same_words).collect();
    match same.as_slice() {
        [one] => catalog.color_choice(&one.id),
        _ => Ok(None),
    }
}

/// The best [`MAX_CHOICES`] colors the matcher found, as the person chooses between them.
fn choices(catalog: &Catalog, ranked: &[Ranked]) -> Result<Vec<ColorChoice>, Error> {
    ranked
        .iter()
        .take(MAX_CHOICES)
        .map(|ranked| catalog.color_choice(&ranked.id))
        .filter_map(Result::transpose)
        .collect()
}

/// A custom spool: starting from the catalog's filament when it has it.
fn custom(catalog: &Catalog, named: Named<'_>) -> Result<Match, Error> {
    let filament = catalog.matching_filament(named.brand, named.material, named.product)?;
    Ok(
        filament.map_or(Match::NotInCatalog, |filament_id| Match::FilamentOnly {
            filament_id,
        }),
    )
}
