//! What an import asks of the catalog besides the match by words (#123, step 8): the color a
//! maker's color code names, the filament a spool's names when none of its colors matches, and a
//! color's names for the person to choose by.

use rusqlite::OptionalExtension;
use serde::Serialize;

use super::Catalog;
use super::Error;
use super::matching::Words;
use super::matching::brand_key;
use super::matching::words;
use super::read::RESOLVE;

/// A catalog color as an import lists it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ColorChoice {
    pub id: String,
    pub filament_id: String,
    pub brand: String,
    /// The filament's name, such as `PLA Basic`.
    pub filament: String,
    pub material: Option<String>,
    /// The color's name, such as `Jade White`.
    pub color: Option<String>,
    pub hex: Option<String>,
}

impl Catalog {
    /// The colors of `brand` sold under the maker's code `code`, such as Bambu Lab's `10101`: the
    /// catalog keeps it as a size's SKU. Compared exactly; the brand as matching compares it.
    pub fn colors_with_code(&self, brand: &str, code: &str) -> Result<Vec<String>, Error> {
        let db = self.db();
        let mut statement = db.prepare(
            "select distinct c.id from sizes s join colors c on c.id = s.color_id \
             join filaments f on f.id = c.filament_id join brands b on b.id = f.brand_id \
             where brand_key(b.name) = ?1 and s.sku = ?2 order by c.id",
        )?;
        let rows =
            statement.query_map(rusqlite::params![brand_key(brand), code], |row| row.get(0))?;
        Ok(rows.collect::<rusqlite::Result<Vec<String>>>()?)
    }

    /// The id of `brand`'s filament whose material and name have the words of `material` and
    /// `product` together, so "PLA" and "PLA Basic" find PLA Basic. The lowest id when several do;
    /// `None` when none does.
    pub fn matching_filament(
        &self,
        brand: &str,
        material: &str,
        product: &str,
    ) -> Result<Option<String>, Error> {
        let wanted = words(&format!("{material} {product}"));
        if !askable(&wanted, brand) {
            return Ok(None);
        }
        let filaments = self.brand_filaments(brand)?;
        Ok(filaments
            .into_iter()
            .find(|(_, named)| *named == wanted)
            .map(|(id, _)| id))
    }

    /// Every filament of `brand`, by id, with the words of its material and name.
    fn brand_filaments(&self, brand: &str) -> Result<Vec<(String, Words)>, Error> {
        let db = self.db();
        let mut statement = db.prepare(
            "select f.id, coalesce(f.material, ''), f.name from filaments f \
             join brands b on b.id = f.brand_id where brand_key(b.name) = ?1 order by f.id",
        )?;
        let rows = statement.query_map([brand_key(brand)], |row| {
            let (material, name): (String, String) = (row.get(1)?, row.get(2)?);
            Ok((row.get(0)?, words(&format!("{material} {name}"))))
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// The ids of filament `id`'s colors.
    pub fn filament_colors(&self, id: &str) -> Result<Vec<String>, Error> {
        let db = self.db();
        let mut statement =
            db.prepare("select id from colors where filament_id = ?1 order by name, id")?;
        let rows = statement.query_map([id], |row| row.get(0))?;
        Ok(rows.collect::<rusqlite::Result<Vec<String>>>()?)
    }

    /// Color `id`'s names and hex, by its own id or another source's id for it, or `None` when
    /// the catalog lacks it.
    pub fn color_choice(&self, id: &str) -> Result<Option<ColorChoice>, Error> {
        Ok(self
            .db()
            .query_row(
                &format!(
                    "select c.id, f.id, b.name, f.name, f.material, c.name, c.hex from colors c \
                     join filaments f on f.id = c.filament_id join brands b on b.id = f.brand_id \
                     where c.id = {RESOLVE}"
                ),
                [id],
                |row| {
                    Ok(ColorChoice {
                        id: row.get(0)?,
                        filament_id: row.get(1)?,
                        brand: row.get(2)?,
                        filament: row.get(3)?,
                        material: row.get(4)?,
                        color: row.get(5)?,
                        hex: row.get(6)?,
                    })
                },
            )
            .optional()?)
    }
}

/// Whether a filament can be looked for: it has words, and its brand has letters or digits.
fn askable(wanted: &Words, brand: &str) -> bool {
    !wanted.is_empty() && !brand_key(brand).is_empty()
}
