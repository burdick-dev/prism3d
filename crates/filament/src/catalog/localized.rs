//! Display names are looked up beside canonical colors, never copied into their records.

use std::collections::BTreeMap;

use icu_locale_core::Locale;
use rusqlite::OptionalExtension;

use super::{Catalog, Error};

/// Bound the locale in a request before parsing it. Even tags with variants and extensions fit.
const MAX_LOCALE_BYTES: usize = 255;

/// A browser language tag, normalized before it is used for a catalog browse read.
#[derive(Debug)]
pub struct CatalogLocale(String);

impl CatalogLocale {
    /// Treat a missing or invalid preference as a request for canonical names.
    pub fn parse(tag: Option<&str>) -> Option<Self> {
        let tag = tag.filter(|tag| tag.len() <= MAX_LOCALE_BYTES)?;
        let locale = tag.parse::<Locale>().ok()?;
        Some(Self(locale.to_string()))
    }

    pub(super) fn tag(&self) -> &str {
        &self.0
    }
}

/// One display name for outer `colors c` and `?2` (the active locale). A hyphen boundary keeps
/// fallback within the same language and the longest matching prefix wins.
pub(super) const LOCALIZED_NAME: &str = "select n.name from color_names n where n.color_id = c.id \
    and (lower(?2) = lower(n.locale) or instr(lower(?2), lower(n.locale) || '-') = 1) \
    order by length(n.locale) desc limit 1";

impl Catalog {
    /// The resolved names for the filament's Colors grid, keyed by canonical color ID.
    pub fn localized_names(
        &self,
        filament_id: &str,
        locale: &CatalogLocale,
    ) -> Result<BTreeMap<String, String>, Error> {
        let db = self.db();
        let mut statement = db.prepare(&format!(
            "select * from (select c.id, ({LOCALIZED_NAME}) as name \
             from colors c where c.filament_id = ?1) where name is not null"
        ))?;
        Ok(statement
            .query_map([filament_id, locale.tag()], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })?
            .collect::<rusqlite::Result<_>>()?)
    }

    /// The resolved name for a canonical color ID, when the catalog has one for the locale.
    pub fn localized_name(
        &self,
        color_id: &str,
        locale: &CatalogLocale,
    ) -> Result<Option<String>, Error> {
        Ok(self
            .db()
            .query_row(
                &format!("select ({LOCALIZED_NAME}) from colors c where c.id = ?1"),
                [color_id, locale.tag()],
                |row| row.get(0),
            )
            .optional()?
            .flatten())
    }
}
