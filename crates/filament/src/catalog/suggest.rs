//! Finding the catalog color a custom spool is (#123, linking custom spools), so Prism3D can
//! suggest the link for a person to confirm. It uses the rules the catalog build matches its
//! sources by (ADR 0016): the brand by its name with case and punctuation ignored, then the words
//! of the material, product and color name together. Sets of words that are the same match. When
//! the hexes are close, so do sets whose words differ only by near misses ("Gary" for "Gray", see
//! [`near_miss`]), and sets of which one holds the other, near misses allowed.

use super::Catalog;
use super::Error;
use super::matching::CLOSE;
use super::matching::Words;
use super::matching::brand_key;
use super::matching::distance;
use super::matching::near_miss;
use super::matching::words;

/// A spool as matching reads it: its brand, material, product and color name, and its hex.
#[derive(Debug, Clone, Copy)]
pub struct Named<'a> {
    pub brand: &'a str,
    pub material: &'a str,
    pub product: &'a str,
    pub color: &'a str,
    pub hex: Option<&'a str>,
}

/// A catalog color a spool matches.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ranked {
    pub id: String,
    /// Its words are the spool's: the best kind of match, and the only kind without close hexes.
    pub same_words: bool,
}

/// A catalog color matching reads.
struct Candidate {
    id: String,
    words: Words,
    hex: Option<String>,
}

impl Catalog {
    /// The id of the catalog color `spool` matches, or `None` when none does. A color whose words
    /// are the spool's wins over one whose words differ by near misses, which wins over one whose
    /// words only hold the spool's or are held by them, exactly before near misses; among equals the
    /// nearest hex wins, then the lowest id.
    pub fn matching_color(&self, spool: Named<'_>) -> Result<Option<String>, Error> {
        Ok(self
            .ranked_colors(spool)?
            .into_iter()
            .next()
            .map(|found| found.id))
    }

    /// Every catalog color `spool` matches, best first, by the order [`Catalog::matching_color`]
    /// picks by.
    pub fn ranked_colors(&self, spool: Named<'_>) -> Result<Vec<Ranked>, Error> {
        let wanted = words(&format!(
            "{} {} {}",
            spool.material, spool.product, spool.color
        ));
        if wanted.is_empty() || brand_key(spool.brand).is_empty() {
            return Ok(Vec::new());
        }
        let candidates = self.candidates(spool.brand)?;
        let near = |hex: &Option<String>| match (spool.hex, hex) {
            (Some(a), Some(b)) => distance(a, b),
            _ => None,
        };
        let mut ranked: Vec<(u8, u32, String)> = candidates
            .into_iter()
            .filter_map(|candidate| {
                let close = near(&candidate.hex);
                let rank = rank(&wanted, &candidate.words, close.is_some_and(|d| d < CLOSE))?;
                Some((rank, close.unwrap_or(u32::MAX), candidate.id))
            })
            .collect();
        ranked.sort();
        Ok(ranked
            .into_iter()
            .map(|(rank, _, id)| Ranked {
                id,
                same_words: rank == 0,
            })
            .collect())
    }

    /// Every color of the brand `brand` names, with the words it is matched by.
    fn candidates(&self, brand: &str) -> Result<Vec<Candidate>, Error> {
        let db = self.db();
        let mut statement = db.prepare(
            "select c.id, f.material, f.name, c.name, c.hex from colors c \
             join filaments f on f.id = c.filament_id join brands b on b.id = f.brand_id \
             where brand_key(b.name) = ?1 order by c.id",
        )?;
        let rows = statement.query_map([brand_key(brand)], |row| {
            let material: Option<String> = row.get(1)?;
            let product: String = row.get(2)?;
            let color: Option<String> = row.get(3)?;
            Ok(Candidate {
                id: row.get(0)?,
                words: words(&format!(
                    "{} {product} {}",
                    material.unwrap_or_default(),
                    color.unwrap_or_default()
                )),
                hex: row.get(4)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }
}

/// How well a color's words match a spool's, best first, or `None` when they do not. Only the
/// same words match without `close` hexes.
fn rank(spool: &Words, color: &Words, close: bool) -> Option<u8> {
    let held = |a: &Words, b: &Words| a.is_subset(b) || b.is_subset(a);
    let near_held = |a: &Words, b: &Words| covers(a, b) || covers(b, a);
    if spool == color {
        Some(0)
    } else if !close {
        None
    } else if covers(spool, color) && covers(color, spool) {
        Some(1)
    } else if held(spool, color) {
        Some(2)
    } else if near_held(spool, color) {
        Some(3)
    } else {
        None
    }
}

/// Whether every word of `a` is in `b`, or is a near miss of a word in `b`.
pub(crate) fn covers(a: &Words, b: &Words) -> bool {
    a.iter()
        .all(|word| b.contains(word) || b.iter().any(|other| near_miss(word, other)))
}
