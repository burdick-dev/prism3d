//! A filament's type, as the catalog places it (burdick-dev/prism3d-filament-catalog#49): a base
//! material plus the one printing trait that changes how it prints most, such as PLA-CF, with the
//! type's default and usual range for each setting, so a setting the filament lacks can be filled
//! with the type's default, and a maker's value far from the usual range can be marked.

use std::collections::BTreeMap;

use rusqlite::Connection;
use rusqlite::OptionalExtension;
use rusqlite::Row;
use serde::Serialize;

use super::Range;
use super::read::malformed;

/// The settings and properties the catalog gives a type's values for, by the names `type_values`
/// uses. Opening the catalog refuses any other.
pub(super) const TYPE_PROPERTIES: [&str; 10] = [
    "nozzle",
    "bed",
    "chamber",
    "print_speed",
    "drying_temp",
    "drying_hours",
    "density",
    "glass_transition",
    "melting_temperature",
    "enclosure",
];

/// The levels `enclosure`'s default is given in: whether the type needs an enclosed printer.
/// Opening the catalog refuses any other.
pub(super) const ENCLOSURE_LEVELS: [&str; 3] = ["required", "recommended", "not_needed"];

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FilamentType {
    /// Such as `pla-cf`.
    pub id: String,
    /// Such as `PLA-CF`.
    pub name: String,
    /// The base material, such as `PLA`.
    pub base: String,
    /// The trait that makes the type, such as `CF`; `None` for the base's own type.
    #[serde(rename = "trait")]
    pub trait_name: Option<String>,
    /// The type's values, by property, such as `nozzle` or `density`. A property the catalog has
    /// no value for is missing.
    pub values: BTreeMap<String, TypeValue>,
}

/// A type's default and usual range for one setting or property.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TypeValue {
    /// The default: a range's ends, or one value as both. `None` when the catalog's table says the
    /// setting is not needed, such as a heated chamber for PLA, or that the plastic has none, such
    /// as ABS's melting point.
    pub default: Option<Range>,
    /// A maker's value outside this is unusual for the type. `None` when there is no range.
    pub usual: Option<Range>,
    /// The type the value was taken for: the type itself or its base, as in "default for PLA".
    pub from_type: TypeName,
    pub source: TypeSource,
    /// For a `table` value, the page that states it. A `catalog` value may name the table's page
    /// whose range widened its usual range.
    pub url: Option<String>,
    /// For a `catalog` value, how many of the type's filaments state it.
    pub count: Option<u32>,
    /// The default of a property given as a level rather than a number: `enclosure`'s, one of
    /// [`ENCLOSURE_LEVELS`]. `None` for the rest.
    pub level: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TypeName {
    pub id: String,
    pub name: String,
}

/// Where a type's value comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum TypeSource {
    /// The catalog's hand-written table of values, each naming the page that states it.
    Table,
    /// Worked out from the catalog's filaments of the type: the median of each end as the
    /// default, and the middle 95% of their values as the usual range.
    Catalog,
}

impl TypeSource {
    /// Every source, by the name `type_values.source` uses.
    pub(super) const ALL: [(&'static str, Self); 2] =
        [("table", Self::Table), ("catalog", Self::Catalog)];

    fn from_id(id: &str) -> Option<Self> {
        Self::ALL
            .iter()
            .find(|(name, _)| *name == id)
            .map(|(_, source)| *source)
    }
}

/// The type `id` names, with its values. `Ok(None)` when the catalog has no such type.
pub(super) fn read(db: &Connection, id: &str) -> rusqlite::Result<Option<FilamentType>> {
    let Some(mut found) = db
        .query_row(
            "select id, name, base, trait from types where id = ?1",
            [id],
            |row| {
                Ok(FilamentType {
                    id: row.get("id")?,
                    name: row.get("name")?,
                    base: row.get("base")?,
                    trait_name: row.get("trait")?,
                    values: BTreeMap::new(),
                })
            },
        )
        .optional()?
    else {
        return Ok(None);
    };
    let mut statement = db.prepare(
        "select v.*, t.name as from_name from type_values v \
         join types t on t.id = v.from_type where v.type_id = ?1",
    )?;
    found.values = statement
        .query_map([id], |row| Ok((row.get("property")?, value(row)?)))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(Some(found))
}

fn value(row: &Row) -> rusqlite::Result<TypeValue> {
    let source: String = row.get("source")?;
    Ok(TypeValue {
        default: Range::of(row.get("low")?, row.get("high")?),
        usual: Range::of(row.get("usual_low")?, row.get("usual_high")?),
        from_type: TypeName {
            id: row.get("from_type")?,
            name: row.get("from_name")?,
        },
        source: TypeSource::from_id(&source)
            .ok_or_else(|| malformed(row, "source", format!("source: unknown {source:?}")))?,
        url: row.get("url")?,
        count: row.get("count")?,
        level: row.get("level")?,
    })
}
