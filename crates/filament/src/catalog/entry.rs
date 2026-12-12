//! A spool's catalog entry as lists show it: the names and few values My spools, Places, drying
//! runs and a spool's page need, read in one query, without the rest of the filament.

use rusqlite::OptionalExtension;
use rusqlite::Row;

use super::Catalog;
use super::Drying;
use super::Error;
use super::read::RESOLVE;
use super::read::json;

/// A color and the filament it is a color of, as lists name them.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub filament: FilamentEntry,
    pub color: ColorEntry,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FilamentEntry {
    pub id: String,
    pub brand: String,
    pub name: String,
    pub material: String,
    /// Millimeters, smallest first.
    pub diameters: Vec<f64>,
    pub drying: Option<Drying>,
    /// g/cm³.
    pub density: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ColorEntry {
    pub id: String,
    pub name: String,
    /// `#RRGGBB`.
    pub hex: Option<String>,
    /// Every hex of a multicolor filament; empty for a single color.
    pub hexes: Vec<String>,
    pub transmission_distance: Option<f64>,
}

impl Catalog {
    /// The entry of the color `id` names, by its own id or another source's id for it. `Ok(None)`
    /// when the catalog lacks it, as it may lack a spool's color added from a newer catalog
    /// (ADR 0018).
    pub fn entry(&self, id: &str) -> Result<Option<Entry>, Error> {
        let db = self.db();
        let entry = db
            .query_row(
                &format!(
                    "select c.id as color_id, c.name as color_name, c.hex, c.hexes, \
                     c.transmission_distance, f.id as filament_id, b.name as brand_name, \
                     f.name as filament_name, f.material, f.diameters, f.drying_temp, \
                     f.drying_hours, f.density \
                     from colors c join filaments f on f.id = c.filament_id \
                     join brands b on b.id = f.brand_id where c.id = {RESOLVE}"
                ),
                [id],
                entry,
            )
            .optional()?;
        Ok(entry)
    }
}

fn entry(row: &Row) -> rusqlite::Result<Entry> {
    Ok(Entry {
        filament: FilamentEntry {
            id: row.get("filament_id")?,
            brand: row.get("brand_name")?,
            name: row.get("filament_name")?,
            material: row
                .get::<_, Option<String>>("material")?
                .unwrap_or_default(),
            diameters: json(row, "diameters")?,
            drying: Drying::of(row.get("drying_temp")?, row.get("drying_hours")?),
            density: row.get("density")?,
        },
        color: ColorEntry {
            id: row.get("color_id")?,
            name: row
                .get::<_, Option<String>>("color_name")?
                .unwrap_or_default(),
            hex: row.get("hex")?,
            hexes: json(row, "hexes")?,
            transmission_distance: row.get("transmission_distance")?,
        },
    })
}
