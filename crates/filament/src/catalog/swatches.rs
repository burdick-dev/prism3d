//! Display-only swatches are kept beside color records, never copied into them.

use std::collections::BTreeMap;

use super::{Catalog, Error};

/// A reviewed fallback for the outer `colors c`. Any sourced hex wins, including a list of hexes.
pub(super) const APPROXIMATE_SWATCH: &str = "select s.hex from color_swatches s \
    where s.color_id = c.id and c.hex is null and coalesce(json_array_length(c.hexes), 0) = 0";

impl Catalog {
    /// Display-only fallbacks for a filament's Colors grid, keyed by canonical color ID.
    ///
    /// # Errors
    /// Returns a query error if the catalog cannot be read.
    pub fn approximate_swatches(
        &self,
        filament_id: &str,
    ) -> Result<BTreeMap<String, String>, Error> {
        let db = self.db();
        let mut statement = db.prepare(&format!(
            "select * from (select c.id, ({APPROXIMATE_SWATCH}) as shade \
             from colors c where c.filament_id = ?1) where shade is not null"
        ))?;
        Ok(statement
            .query_map([filament_id], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?)
    }
}
