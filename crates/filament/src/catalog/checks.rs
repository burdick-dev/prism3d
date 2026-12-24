//! What opening the catalog checks before the service answers from it, so a catalog the readers
//! cannot read is refused where the image is built, never at a request: its schema, the sources it
//! names, the JSON in its columns, that each id names one color, the kind of each erratum, and
//! the filament types and their values (ADR 0018).

use rusqlite::Connection;

use super::Family;
use super::SCHEMA;
use super::Source;
use super::Unreadable;
use super::filament_type::ENCLOSURE_LEVELS;
use super::filament_type::TYPE_PROPERTIES;
use super::filament_type::TypeSource;

type SchemaEntry = (String, String, Option<String>);

/// Runs every check, in order.
pub(super) fn all(db: &Connection) -> Result<(), Unreadable> {
    schema(db)?;
    sources(db)?;
    json(db)?;
    origins(db)?;
    aliases(db)?;
    errata(db)?;
    measurements(db)?;
    swatches(db)?;
    types(db)
}

fn swatches(db: &Connection) -> Result<(), Unreadable> {
    // Display-only codes are used in CSS, so only a plain RGB hex is accepted.
    none(
        db,
        "select color_id from color_swatches where typeof(hex) <> 'text' or length(hex) <> 7 \
         or substr(hex, 1, 1) <> '#' or substr(hex, 2) glob '*[^0-9a-fA-F]*'",
        "color_swatches.hex",
        "is not an RGB hex code",
    )
}

/// Every table and index, as `(type, name, sql)`.
fn schema_of(db: &Connection) -> rusqlite::Result<Vec<SchemaEntry>> {
    let mut statement = db.prepare(
        "select type, name, sql from sqlite_master where name not like 'sqlite_%' \
         order by type, name",
    )?;
    statement
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
        .collect()
}

/// Refuses a catalog whose tables or indexes differ in any way from [`SCHEMA`].
fn schema(db: &Connection) -> Result<(), Unreadable> {
    let expected = Connection::open_in_memory()?;
    expected.execute_batch(SCHEMA)?;
    let (want, have) = (schema_of(&expected)?, schema_of(db)?);
    if want == have {
        return Ok(());
    }
    let mut differs: Vec<String> = want
        .iter()
        .filter(|entry| !have.contains(entry))
        .chain(have.iter().filter(|entry| !want.contains(entry)))
        .map(|(_, name, _)| name.clone())
        .collect();
    // A table in both, with a different definition, is named once.
    differs.sort_unstable();
    differs.dedup();
    Err(Unreadable::Schema(differs))
}

/// The first few values `sql` answers, one text column each.
fn found(db: &Connection, sql: &str) -> rusqlite::Result<Vec<String>> {
    let mut statement = db.prepare(&format!("{sql} limit 5"))?;
    statement.query_map([], |row| row.get(0))?.collect()
}

/// Refuses a catalog when `sql` finds anything, naming what it found: `place` is the table, or
/// the table and column, at fault, and `fault` says what is wrong there.
fn none(db: &Connection, sql: &str, place: &str, fault: &str) -> Result<(), Unreadable> {
    let found = found(db, sql)?;
    if found.is_empty() {
        return Ok(());
    }
    Err(Unreadable::Rows {
        place: place.to_owned(),
        fault: fault.to_owned(),
        found,
    })
}

/// Refuses a catalog whose `sources` table names a source Prism3D cannot show.
fn sources(db: &Connection) -> Result<(), Unreadable> {
    let mut statement = db.prepare("select id from sources order by id")?;
    let ids: Vec<String> = statement
        .query_map([], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let unknown: Vec<String> = ids
        .into_iter()
        .filter(|id| Source::from_id(id).is_none())
        .collect();
    if unknown.is_empty() {
        return Ok(());
    }
    Err(Unreadable::UnknownSources(unknown))
}

/// The JSON columns readers parse, and what each must hold when it is not null.
const ARRAYS: [(&str, &str, &str); 4] = [
    ("filaments", "diameters", "number"),
    ("colors", "hexes", "text"),
    ("colors", "families", "text"),
    ("colors", "traits", "text"),
];
/// The tables with a `sources` map, and the column that names a row in them.
const OBJECTS: [(&str, &str); 3] = [("filaments", "id"), ("colors", "id"), ("sizes", "color_id")];

/// Refuses a catalog with a JSON column that does not parse as what its readers expect: arrays
/// of numbers or text, `sources` objects of text, and only the color families the filter knows.
fn json(db: &Connection) -> Result<(), Unreadable> {
    for (table, column, kind) in ARRAYS {
        none(
            db,
            &format!(
                "select id from {table} where {column} is not null and \
                 (not json_valid({column}) or json_type({column}) <> 'array' or exists \
                 (select 1 from json_each({table}.{column}) j where j.type not in ({})))",
                if kind == "number" {
                    "'integer', 'real'"
                } else {
                    "'text'"
                }
            ),
            &format!("{table}.{column}"),
            "is not a JSON array of {kind}s in rows",
        )?;
    }
    for (table, key) in OBJECTS {
        none(
            db,
            &format!(
                "select {key} from {table} where sources is not null and \
                 (not json_valid(sources) or json_type(sources) <> 'object' or exists \
                 (select 1 from json_each({table}.sources) j where j.type <> 'text'))"
            ),
            &format!("{table}.sources"),
            "is not a JSON object of source ids in rows",
        )?;
    }
    let families: Vec<String> = Family::ALL
        .iter()
        .map(|family| format!("'{}'", family.id()))
        .collect();
    none(
        db,
        &format!(
            "select distinct j.value from colors c, json_each(c.families) j \
             where j.value not in ({})",
            families.join(", ")
        ),
        "colors.families",
        "names families the color filter does not know",
    )
}

/// Refuses a catalog whose rows name a source its `sources` table lacks: every origin, every
/// source of a result, erratum, store link or alias, and every source in a `sources` map. A
/// filament's or color's origin and a result's or erratum's source are required.
fn origins(db: &Connection) -> Result<(), Unreadable> {
    let unknown = "not in (select id from sources)";
    // (table, column, whether a row must name one)
    let columns = [
        ("filaments", "origin", true),
        ("colors", "origin", true),
        ("measurements", "source", true),
        ("errata", "source", true),
        ("brands", "origin", false),
        ("color_aliases", "source", false),
        ("store_links", "source", false),
    ];
    for (table, column, required) in columns {
        let missing = if required {
            format!("{column} is null or ")
        } else {
            String::new()
        };
        none(
            db,
            &format!(
                "select distinct coalesce({column}, 'null') from {table} \
                 where {missing}{column} {unknown}"
            ),
            &format!("{table}.{column}"),
            "names sources the catalog's sources table lacks",
        )?;
    }
    for (table, _) in OBJECTS {
        none(
            db,
            &format!(
                "select distinct j.value from {table}, json_each({table}.sources) j \
                 where j.value {unknown}"
            ),
            &format!("{table}.sources"),
            "names sources the catalog's sources table lacks",
        )?;
    }
    Ok(())
}

/// Refuses a catalog where an alias is another color's own id, or names no color. A color id must
/// name one color, whichever way it is looked up (ADR 0016).
fn aliases(db: &Connection) -> Result<(), Unreadable> {
    none(
        db,
        "select a.alias from color_aliases a join colors c on c.id = a.alias \
         where a.color_id <> c.id",
        "color_aliases",
        "gives other colors' own ids to a color",
    )?;
    none(
        db,
        "select a.alias from color_aliases a \
         where not exists (select 1 from colors c where c.id = a.color_id)",
        "color_aliases",
        "names colors the catalog lacks",
    )
}

/// Why the catalog holds a value back from a maker's sheet: it failed one of the catalog's checks,
/// the sheet's reader doubts it, or a rule leaves it out; or what befell a whole sheet: held back,
/// or not fetched or read when last checked.
const ERRATA_KINDS: [&str; 6] = [
    "failed_check",
    "doubted",
    "excluded_by_rule",
    "sheet_held_back",
    "not_fetched",
    "not_read",
];

/// Each erratum column the filament page reads, with the storage classes it reads it from: text,
/// a number, or either of those or null.
const ERRATA_COLUMNS: [(&str, &str); 8] = [
    ("url", "'text'"),
    ("reason", "'text'"),
    ("property", "'text', 'null'"),
    ("direction", "'text', 'null'"),
    ("unit", "'text', 'null'"),
    ("quote", "'text', 'null'"),
    ("value", "'real', 'integer', 'null'"),
    ("plus_minus", "'real', 'integer', 'null'"),
];

/// Refuses a catalog with an erratum of a kind this Prism3D does not know.
fn errata(db: &Connection) -> Result<(), Unreadable> {
    none(
        db,
        &format!(
            "select distinct kind from errata where kind not in ({})",
            quoted(ERRATA_KINDS)
        ),
        "errata.kind",
        "names kinds this Prism3D does not know",
    )
}

/// How a result's test pieces were made: printed, injection moulded, or printed then annealed.
const MADE: [&str; 3] = ["printed", "moulded", "annealed"];

/// Refuses a catalog with a result whose pieces were made in a way this Prism3D does not know, with
/// neither a value nor a range or bound, or with a range whose lowest is above its highest.
fn measurements(db: &Connection) -> Result<(), Unreadable> {
    none(
        db,
        &format!(
            "select distinct made from measurements where made not in ({})",
            quoted(MADE)
        ),
        "measurements.made",
        "names ways this Prism3D does not know",
    )?;
    none(
        db,
        "select distinct filament_id || ' ' || position from measurements \
         where value is null and low is null and high is null",
        "measurements",
        "has results with neither a value nor a range",
    )?;
    none(
        db,
        "select distinct filament_id || ' ' || position from measurements where low > high",
        "measurements",
        "has ranges whose lowest is above their highest",
    )
}

/// Refuses a catalog with an erratum column the filament page could not read as what it holds.
/// Only the image build's check runs this: a running service skips such an erratum instead, as a
/// footnote is never worth refusing a catalog for once it is in place.
pub(super) fn errata_columns(db: &Connection) -> Result<(), Unreadable> {
    for (column, classes) in ERRATA_COLUMNS {
        none(
            db,
            &format!(
                "select distinct filament_id || ' ' || position from errata \
                 where typeof({column}) not in ({classes})"
            ),
            &format!("errata.{column}"),
            "holds a value of the wrong type",
        )?;
    }
    Ok(())
}

/// `'a', 'b'`: `names` quoted as a list for SQL's `in`. Only for names this code holds.
fn quoted<'a>(names: impl IntoIterator<Item = &'a str>) -> String {
    let quoted: Vec<String> = names.into_iter().map(|name| format!("'{name}'")).collect();
    quoted.join(", ")
}

/// Refuses a catalog whose filament types cannot be read as the filament page reads them: a
/// filament, a type's value, or the type a value was taken for, naming a type the catalog lacks;
/// a value for a property this Prism3D does not know; a value from a source other than the
/// catalog's table or its filaments; or an enclosure level this Prism3D does not know.
fn types(db: &Connection) -> Result<(), Unreadable> {
    let unknown = "not in (select id from types)";
    for (table, column) in [
        ("filaments", "type_id"),
        ("type_values", "type_id"),
        ("type_values", "from_type"),
    ] {
        none(
            db,
            &format!("select distinct {column} from {table} where {column} {unknown}"),
            &format!("{table}.{column}"),
            "names types the catalog's types table lacks",
        )?;
    }
    none(
        db,
        &format!(
            "select distinct property from type_values where property not in ({})",
            quoted(TYPE_PROPERTIES)
        ),
        "type_values.property",
        "names properties this Prism3D does not know",
    )?;
    none(
        db,
        &format!(
            "select distinct source from type_values where source not in ({})",
            quoted(TypeSource::ALL.map(|(name, _)| name))
        ),
        "type_values.source",
        "names sources this Prism3D does not know",
    )?;
    none(
        db,
        &format!(
            "select distinct level from type_values where level not in ({})",
            quoted(ENCLOSURE_LEVELS)
        ),
        "type_values.level",
        "names levels this Prism3D does not know",
    )
}
