//! Finding the catalog color a custom spool is (#123, linking custom spools), so Prism3D can
//! suggest the link for a person to confirm. It uses the rules the catalog build matches its
//! sources by (ADR 0016): the brand by its name with case and punctuation ignored, then the words
//! of the material, product and color name together. Sets of words that are the same match; when
//! one set holds the other, the hexes must also be close.

use super::Catalog;
use super::Error;
use super::matching::CLOSE;
use super::matching::Words;
use super::matching::brand_key;
use super::matching::distance;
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

/// A catalog color matching reads.
struct Candidate {
    id: String,
    words: Words,
    hex: Option<String>,
}

impl Catalog {
    /// The id of the catalog color `spool` matches, or `None` when none does. A color whose words
    /// are the spool's wins over one whose words only hold the spool's or are held by them; among
    /// equals the nearest hex wins, then the lowest id.
    pub fn matching_color(&self, spool: Named<'_>) -> Result<Option<String>, Error> {
        let wanted = words(&format!(
            "{} {} {}",
            spool.material, spool.product, spool.color
        ));
        if wanted.is_empty() || brand_key(spool.brand).is_empty() {
            return Ok(None);
        }
        let candidates = self.candidates(spool.brand)?;
        let near = |hex: &Option<String>| match (spool.hex, hex) {
            (Some(a), Some(b)) => distance(a, b),
            _ => None,
        };
        let best = candidates
            .iter()
            .filter_map(|candidate| {
                let close = near(&candidate.hex);
                let same = candidate.words == wanted;
                let held = candidate.words.is_subset(&wanted) || wanted.is_subset(&candidate.words);
                let matches = same || (held && close.is_some_and(|d| d < CLOSE));
                matches.then(|| (!same, close.unwrap_or(u32::MAX), &candidate.id))
            })
            .min();
        Ok(best.map(|(_, _, id)| id.clone()))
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
