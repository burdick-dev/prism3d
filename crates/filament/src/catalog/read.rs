//! A filament and its colors as the filament page shows them, read from the catalog's rows.

use std::collections::HashMap;

use rusqlite::Connection;
use rusqlite::OptionalExtension;
use rusqlite::Row;

use super::Amount;
use super::Brand;
use super::Catalog;
use super::Color;
use super::Drying;
use super::Erratum;
use super::ErratumKind;
use super::Error;
use super::Filament;
use super::Hardness;
use super::Made;
use super::Measurement;
use super::Range;
use super::Size;
use super::SizeSummary;
use super::Source;
use super::Sources;
use super::Spool;
use super::StoreLink;
use super::filament_type;

/// The color an id names: a color's own id, or another source's id for it from `color_aliases`,
/// which is looked up first (ADR 0018).
pub(super) const RESOLVE: &str =
    "coalesce((select color_id from color_aliases where alias = ?1), ?1)";

/// The order a filament's colors are listed in.
const COLOR_ORDER: &str = "order by fold(name), id";

impl Catalog {
    /// A filament with everything its page shows. `Ok(None)` when the catalog has no such filament.
    pub fn filament(&self, id: &str) -> Result<Option<Filament>, Error> {
        Ok(read(&self.db(), id)?)
    }

    /// A color, by its own id or another source's id for it, and the filament it is a color of,
    /// with all of that filament's colors. `Ok(None)` when the catalog lacks it, as it may lack a
    /// spool's color added from a newer catalog (ADR 0018). Lists that only name a spool's color
    /// read [`Catalog::entry`] instead.
    pub fn color(&self, id: &str) -> Result<Option<(Filament, Color)>, Error> {
        let db = self.db();
        let found: Option<(String, String)> = db
            .query_row(
                &format!("select id, filament_id from colors where id = {RESOLVE}"),
                [id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        let Some((color, filament)) = found else {
            return Ok(None);
        };
        let Some(filament) = read(&db, &filament)? else {
            return Ok(None);
        };
        let color = filament
            .colors
            .iter()
            .find(|known| known.id == color)
            .cloned();
        Ok(color.map(|color| (filament, color)))
    }
}

fn read(db: &Connection, id: &str) -> rusqlite::Result<Option<Filament>> {
    let Some((mut filament, type_id)) = db
        .query_row(
            "select f.*, b.name as brand_name from filaments f \
             join brands b on b.id = f.brand_id where f.id = ?1",
            [id],
            |row| Ok((filament(row)?, row.get::<_, Option<String>>("type_id")?)),
        )
        .optional()?
    else {
        return Ok(None);
    };
    if let Some(type_id) = type_id {
        filament.filament_type = filament_type::read(db, &type_id)?;
    }
    filament.datasheet = measurements(db, id)?;
    filament.errata = errata(db, id)?;
    filament.colors = colors(db, id)?;
    filament.sizes = summary(&filament.colors);
    Ok(Some(filament))
}

fn range(row: &Row, low: &str, high: &str) -> rusqlite::Result<Option<Range>> {
    Ok(Range::of(row.get(low)?, row.get(high)?))
}

/// A failure to read `column` as what it should hold. Opening the catalog checks every row, so
/// this is a fault, never a person's mistake.
pub(super) fn malformed(row: &Row, column: &str, why: String) -> rusqlite::Error {
    let at = row.as_ref().column_index(column).unwrap_or(0);
    rusqlite::Error::FromSqlConversionFailure(at, rusqlite::types::Type::Text, why.into())
}

/// A JSON column, such as `hexes`; its empty value when the column is null.
pub(super) fn json<T: serde::de::DeserializeOwned + Default>(
    row: &Row,
    column: &str,
) -> rusqlite::Result<T> {
    match row.get::<_, Option<String>>(column)? {
        Some(text) => serde_json::from_str(&text)
            .map_err(|error| malformed(row, column, format!("{column}: {error}"))),
        None => Ok(T::default()),
    }
}

fn list<T: serde::de::DeserializeOwned>(row: &Row, column: &str) -> rusqlite::Result<Vec<T>> {
    json(row, column)
}

/// A source column. Opening the catalog refuses a source Prism3D does not know.
fn source(row: &Row, column: &str) -> rusqlite::Result<Source> {
    let id: Option<String> = row.get(column)?;
    id.as_deref()
        .and_then(Source::from_id)
        .ok_or_else(|| malformed(row, column, format!("{column}: unknown source {id:?}")))
}

fn sources(row: &Row) -> rusqlite::Result<Sources> {
    let text: Option<String> = row.get("sources")?;
    Sources::parse(text.as_deref()).map_err(|why| malformed(row, "sources", why))
}

fn flag(row: &Row, column: &str) -> rusqlite::Result<bool> {
    Ok(row.get::<_, Option<i64>>(column)?.unwrap_or(0) != 0)
}

fn filament(row: &Row) -> rusqlite::Result<Filament> {
    let shore: Option<String> = row.get("shore_scale")?;
    let shore_value: Option<f64> = row.get("shore_value")?;
    Ok(Filament {
        id: row.get("id")?,
        origin: source(row, "origin")?,
        brand: Brand {
            id: row.get("brand_id")?,
            name: row.get("brand_name")?,
        },
        name: row.get("name")?,
        material: row
            .get::<_, Option<String>>("material")?
            .unwrap_or_default(),
        filament_type: None,
        made_of: row.get("made_of")?,
        diameters: list(row, "diameters")?,
        diameter_tolerance: row.get("diameter_tolerance")?,
        density: row.get("density")?,
        nozzle: range(row, "nozzle_min", "nozzle_max")?,
        bed: range(row, "bed_min", "bed_max")?,
        chamber: range(row, "chamber_min", "chamber_max")?,
        drying: Drying::of(row.get("drying_temp")?, row.get("drying_hours")?),
        fan: range(row, "fan_min", "fan_max")?,
        max_flow: row.get("max_flow")?,
        print_speed: range(row, "print_speed_min", "print_speed_max")?,
        enclosure: row.get("enclosure")?,
        min_nozzle: row.get("min_nozzle")?,
        shore_hardness: shore
            .and_then(|scale| scale.chars().next())
            .zip(shore_value)
            .map(|(scale, value)| Hardness { scale, value }),
        data_sheet_url: row.get("data_sheet_url")?,
        safety_sheet_url: row.get("safety_sheet_url")?,
        datasheet: Vec::new(),
        errata: Vec::new(),
        discontinued: flag(row, "discontinued")?,
        sources: sources(row)?,
        colors: Vec::new(),
        sizes: Vec::new(),
    })
}

fn measurements(db: &Connection, filament: &str) -> rusqlite::Result<Vec<Measurement>> {
    let mut statement =
        db.prepare("select * from measurements where filament_id = ?1 order by position")?;
    statement
        .query_map([filament], |row| {
            Ok(Measurement {
                property: row.get("property")?,
                direction: row.get("direction")?,
                amount: Amount {
                    value: row.get("value")?,
                    plus_minus: row.get("plus_minus")?,
                    low: row.get("low")?,
                    high: row.get("high")?,
                    approximate: flag(row, "approximate")?,
                    made: made(row)?,
                },
                unit: row.get("unit")?,
                standard: row.get("standard")?,
                source: source(row, "source")?,
            })
        })?
        .collect()
}

/// How a result's test pieces were made. Opening the catalog refuses a way Prism3D does not know.
fn made(row: &Row) -> rusqlite::Result<Option<Made>> {
    let id: Option<String> = row.get("made")?;
    id.map(|id| {
        Made::of(&id).ok_or_else(|| malformed(row, "made", format!("made: unknown way {id:?}")))
    })
    .transpose()
}

/// The filament's errata, in the catalog's order. An erratum the page could not read is skipped,
/// never a failure: the image build's check refuses one, and a catalog put in place another way
/// loses only that footnote.
fn errata(db: &Connection, filament: &str) -> rusqlite::Result<Vec<Erratum>> {
    let mut statement =
        db.prepare("select * from errata where filament_id = ?1 order by position")?;
    let rows = statement.query_map([filament], erratum)?;
    Ok(rows.filter_map(Result::ok).flatten().collect())
}

/// One erratum; `None` for one of a kind this Prism3D does not know.
fn erratum(row: &Row) -> rusqlite::Result<Option<Erratum>> {
    let Some(kind) = ErratumKind::of(&row.get::<_, String>("kind")?) else {
        return Ok(None);
    };
    Ok(Some(Erratum {
        source: source(row, "source")?,
        url: row.get("url")?,
        property: row.get("property")?,
        direction: row.get("direction")?,
        value: row.get("value")?,
        plus_minus: row.get("plus_minus")?,
        unit: row.get("unit")?,
        quote: row.get("quote")?,
        reason: row.get("reason")?,
        kind,
    }))
}

fn colors(db: &Connection, filament: &str) -> rusqlite::Result<Vec<Color>> {
    let mut sizes = sizes(db, filament)?;
    let mut statement = db.prepare(&format!(
        "select * from colors where filament_id = ?1 {COLOR_ORDER}"
    ))?;
    statement
        .query_map([filament], |row| {
            let id: String = row.get("id")?;
            let lab = (row.get("lab_l")?, row.get("lab_a")?, row.get("lab_b")?);
            Ok(Color {
                sizes: sizes.remove(&id).unwrap_or_default(),
                id,
                origin: source(row, "origin")?,
                name: row.get::<_, Option<String>>("name")?.unwrap_or_default(),
                hex: row.get("hex")?,
                hexes: list(row, "hexes")?,
                transmission_distance: row.get("transmission_distance")?,
                lab: match lab {
                    (Some(l), Some(a), Some(b)) => Some([l, a, b]),
                    _ => None,
                },
                ral: row.get("ral")?,
                pantone: row.get("pantone")?,
                traits: list(row, "traits")?,
                discontinued: flag(row, "discontinued")?,
                sources: sources(row)?,
            })
        })?
        .collect()
}

/// The sizes of every color of a filament, by color, each with its store links.
fn sizes(db: &Connection, filament: &str) -> rusqlite::Result<HashMap<String, Vec<Size>>> {
    let mut statement = db.prepare(
        "select s.*, (select json_group_array(json_array(l.store, l.url)) from \
           (select store, url from store_links l where l.color_id = s.color_id \
            and l.diameter = s.diameter and l.refill = s.refill and l.weight = s.weight \
            order by store) l) as stores \
         from sizes s join colors c on c.id = s.color_id where c.filament_id = ?1 \
         order by s.diameter, s.refill, s.weight",
    )?;
    let mut sizes: HashMap<String, Vec<Size>> = HashMap::new();
    let rows = statement.query_map([filament], |row| {
        let spool = match (
            row.get("spool_outer_diameter")?,
            row.get("spool_width")?,
            row.get("spool_hole_diameter")?,
        ) {
            (Some(outer_diameter), Some(width), Some(hole_diameter)) => Some(Spool {
                outer_diameter,
                width,
                hole_diameter,
            }),
            _ => None,
        };
        let stores: Vec<(String, String)> = list(row, "stores")?;
        Ok((
            row.get::<_, String>("color_id")?,
            Size {
                weight: row.get("weight")?,
                diameter: row.get("diameter")?,
                refill: flag(row, "refill")?,
                empty_spool_weight: row.get("empty_spool_weight")?,
                barcode: row.get("barcode")?,
                sku: row.get("sku")?,
                spool,
                stores: stores
                    .into_iter()
                    .map(|(store, url)| StoreLink { store, url })
                    .collect(),
                sources: sources(row)?,
            },
        ))
    })?;
    for row in rows {
        let (color, size) = row?;
        sizes.entry(color).or_default().push(size);
    }
    Ok(sizes)
}

/// How the filament is sold across its colors: one entry per diameter, refill and weight, in that
/// order, with every store that sells any color of it. A spool's weight and size are taken from
/// the color whose source wins.
fn summary(colors: &[Color]) -> Vec<SizeSummary> {
    let mut summary: Vec<SizeSummary> = Vec::new();
    for size in colors.iter().flat_map(|color| &color.sizes) {
        let key = |known: &SizeSummary| {
            known.diameter == size.diameter
                && known.refill == size.refill
                && known.weight == size.weight
        };
        let at = match summary.iter().position(key) {
            Some(at) => at,
            None => {
                summary.push(SizeSummary {
                    weight: size.weight,
                    diameter: size.diameter,
                    refill: size.refill,
                    empty_spool_weight: None,
                    spool: None,
                    stores: Vec::new(),
                    sources: Sources::default(),
                });
                summary.len() - 1
            }
        };
        take(&mut summary[at], size);
    }
    summary.sort_by(|a, b| {
        a.diameter
            .total_cmp(&b.diameter)
            .then(a.refill.cmp(&b.refill))
            .then(a.weight.total_cmp(&b.weight))
    });
    summary
}

/// Takes a color's size into the filament's: its stores, and its spool's weight and size where
/// they come from a source that wins over what the filament has.
fn take(summary: &mut SizeSummary, size: &Size) {
    let wins = |summary: &SizeSummary, field: &str| match (
        size.sources.get(field),
        summary.sources.get(field),
    ) {
        (Some(offered), Some(known)) => offered < known,
        (Some(_), None) => true,
        (None, _) => false,
    };
    if size.empty_spool_weight.is_some() && wins(summary, "empty_spool_weight") {
        summary.empty_spool_weight = size.empty_spool_weight;
        summary.sources.set(
            "empty_spool_weight",
            size.sources.get("empty_spool_weight").expect("a source"),
        );
    }
    if size.spool.is_some() && wins(summary, "spool") {
        summary.spool = size.spool;
        summary
            .sources
            .set("spool", size.sources.get("spool").expect("a source"));
    }
    for link in &size.stores {
        if !summary.stores.contains(&link.store) {
            summary.stores.push(link.store.clone());
        }
    }
}
