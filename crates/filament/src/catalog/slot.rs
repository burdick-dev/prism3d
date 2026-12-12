//! Finding the catalog color of a spool a printer reports in a slot (#12), so Add a spool can
//! open filled in from it. A printer names the spool's brand, product and color as its tag
//! records them, such as Bambu Lab, "PLA Basic" and `#FF6A13`.

use rusqlite::OptionalExtension;

use super::Catalog;
use super::Entry;
use super::Error;
use super::matching::CLOSE;
use super::matching::brand_key;
use super::matching::product_key;

impl Catalog {
    /// The color of `brand`'s `product` nearest to `hex`, or `None` when the catalog has no such
    /// filament or none of its colors is close. The product's name is compared by its words, so
    /// "PLA Basic" finds "Basic PLA" too.
    pub fn slot_color(
        &self,
        brand: &str,
        product: &str,
        hex: &str,
    ) -> Result<Option<Entry>, Error> {
        let nearest: Option<String> = self
            .db()
            .query_row(
                "select c.id from filaments f join brands b on b.id = f.brand_id \
                 join colors c on c.filament_id = f.id \
                 where brand_key(b.name) = ?1 and product_key(f.name) = ?2 \
                 and hex_distance(c.hex, ?3) < ?4 \
                 order by hex_distance(c.hex, ?3), c.id limit 1",
                rusqlite::params![brand_key(brand), product_key(product), hex, CLOSE],
                |row| row.get(0),
            )
            .optional()?;
        match nearest {
            Some(id) => self.entry(&id),
            None => Ok(None),
        }
    }
}
