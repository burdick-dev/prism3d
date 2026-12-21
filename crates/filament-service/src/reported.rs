//! Places shows each printer reading independently of which inventory spool is assigned there.
//! RFID identifies a spool, not its material, color or weight. A disagreement is shown to the
//! person, not used to change the spool's own values (ADR 0019).

use std::collections::HashMap;

use chrono::{DateTime, Utc};
use filament::catalog::CLOSE;
use filament::catalog::Catalog;
use filament::catalog::Family;
use filament::catalog::distance;
use filament::catalog::is_support;
use filament::catalog::material_name;
use serde::Serialize;
use sqlx::PgPool;
use uuid::Uuid;

use crate::Failure;
use crate::details::Stored;
use crate::details::stored;
use crate::printer_moves::report_place;

#[derive(Debug, Default, Serialize)]
pub struct PrinterSlots {
    readings: Vec<Reading>,
    reported: Vec<Reported>,
    notes: Vec<Note>,
}

/// The same slot values as the printer card, including loaded positions with no filament details.
#[derive(Debug, Serialize)]
struct Reading {
    position: Option<i32>,
    seen_at: DateTime<Utc>,
    loaded: bool,
    material: Option<String>,
    color: Option<String>,
    remaining: Option<f64>,
    /// The RFID owner, even when a later manual move superseded the printer reading.
    linked_code: Option<String>,
}

/// A qualification such as the H3C's first tool possibly using the external holder.
#[derive(Debug, Serialize)]
struct Note {
    position: Option<i32>,
    note: String,
}

/// A spot whose report differs from the spool placed there, or that has an unclaimed tag.
#[derive(Debug, Serialize)]
struct Reported {
    /// The AMS position, or `null` on an external holder.
    position: Option<i32>,
    /// What the printer reports, as a person reads it: "Orange PETG".
    filament: String,
    /// Only an unclaimed tag can be linked. The write checks this slot again.
    #[serde(skip_serializing_if = "Option::is_none")]
    rfid_tag: Option<serde_json::Value>,
}

#[derive(Debug, sqlx::FromRow)]
struct Row {
    place_id: Uuid,
    position: Option<i32>,
    seen_at: DateTime<Utc>,
    loaded: bool,
    material: Option<String>,
    color: Option<String>,
    remaining: Option<f64>,
    note: Option<String>,
    linked_code: Option<String>,
    brand: Option<String>,
    product: Option<String>,
    rfid_tag: Option<serde_json::Value>,
    /// Compare against actual inventory values, even for a spool that has an RFID tag.
    spools: Vec<sqlx::types::Json<Stored>>,
}

/// Use one snapshot for readings, mismatches and notes. The place and position are physical,
/// not the printer's display order or the tool currently feeding the job.
pub async fn by_place(
    pool: &PgPool,
    catalog: &Catalog,
) -> Result<HashMap<Uuid, PrinterSlots>, Failure> {
    let rows: Vec<Row> = sqlx::query_as(concat!(
        "select distinct on (p.id, pp.position) p.id as place_id, pp.seen_at, \
         case when p.kind = 'ams' then pp.position end as position, \
         pp.loaded, pp.material, pp.color, pp.remaining, pp.brand, pp.product, pp.note, \
         owner.code as linked_code, \
         case when owner.id is null and pp.tag_kind is not null and btrim(pp.tag) <> '' then \
           jsonb_strip_nulls(jsonb_build_object('printer', pp.printer_id, 'kind', pp.tag_kind, \
             'value', upper(btrim(pp.tag)), 'unit_id', pp.unit_id, \
             'slot', case when pp.unit_id is not null then pp.position end, \
             'holder', case when pp.unit_id is null then pp.holder end)) end as rfid_tag, \
         array(select ",
        stored!(),
        " from spools s where s.place_id = p.id and s.archived_at is null \
             and (s.catalog_id is not null or s.details is not null) \
             and s.position is not distinct from (case when p.kind = 'ams' then pp.position end) \
             order by s.number) as spools \
         from printer_positions pp ",
        report_place!(),
        " left join spool_tags t on pp.loaded and t.kind = pp.tag_kind \
             and t.value = upper(btrim(pp.tag)) and t.released_at is null \
         left join spools owner on owner.id = t.spool_id and owner.archived_at is null \
         where pp.attached and not pp.unreported \
         order by p.id, pp.position, pp.seen_at desc, pp.printer_id",
    ))
    .fetch_all(pool)
    .await?;
    let mut found: HashMap<Uuid, PrinterSlots> = HashMap::new();
    for row in rows {
        found.entry(row.place_id).or_default().add(catalog, row)?;
    }
    Ok(found)
}

impl PrinterSlots {
    fn add(&mut self, catalog: &Catalog, row: Row) -> Result<(), Failure> {
        let position = row.position;
        if let Some(filament) = discrepancy(catalog, &row)? {
            self.reported.push(Reported {
                position,
                filament,
                rfid_tag: row.rfid_tag,
            });
        }
        if let Some(note) = row.note {
            self.notes.push(Note { position, note });
        }
        self.readings.push(Reading {
            position,
            seen_at: row.seen_at,
            loaded: row.loaded,
            material: row.material,
            color: row.color,
            remaining: row.remaining,
            linked_code: row.linked_code,
        });
        Ok(())
    }
}

fn discrepancy(catalog: &Catalog, row: &Row) -> Result<Option<String>, Failure> {
    if !row.loaded || (row.rfid_tag.is_none() && matches_one(row)) {
        return Ok(None);
    }
    Ok(filament(catalog, row)?.or_else(|| {
        row.rfid_tag
            .as_ref()
            .map(|_| "an unknown RFID tag".to_string())
    }))
}

/// Whether the report could be one of the spools placed in its spot: the same material, when it
/// reports one, and a close color, when it reports one, by the spools' own values. A spool
/// without a copy of a catalog color is not doubted.
fn matches_one(row: &Row) -> bool {
    for spool in &row.spools {
        let Some(entry) = spool.0.entry() else {
            return true;
        };
        // A catalog entry with no material, or a report with none, cannot differ in material.
        let known = &entry.filament.material;
        let material = known.trim().is_empty()
            || row
                .material
                .as_deref()
                .is_none_or(|reported| same_material(reported, known));
        let color = row.color.as_deref().is_none_or(|reported| {
            let mut hexes = entry.color.hex.iter().chain(&entry.color.hexes).peekable();
            hexes.peek().is_none()
                || hexes.any(|hex| distance(reported, hex).is_none_or(|far| far < CLOSE))
        });
        if material && color {
            return true;
        }
    }
    false
}

/// Materials are the same when one's words begin the other's, so "PETG" is "PETG-HF" and "PLA"
/// is "PLA Matte", but "PLA" is not "PETG", nor "PC" "PCTG". A support's code is only itself:
/// "PLA-S" is not "PLA".
fn same_material(a: &str, b: &str) -> bool {
    if is_support(a) || is_support(b) {
        return a.trim().eq_ignore_ascii_case(b.trim());
    }
    let words = |text: &str| -> Vec<String> {
        text.split(|c: char| !c.is_ascii_alphanumeric())
            .filter(|word| !word.is_empty())
            .map(str::to_ascii_uppercase)
            .collect()
    };
    let (a, b) = (words(a), words(b));
    !a.is_empty() && !b.is_empty() && (a.starts_with(&b) || b.starts_with(&a))
}

/// "Orange PETG": the catalog's name for the color the printer describes when the catalog has
/// it, else the color's family, then the material. `None` when it reports neither.
fn filament(catalog: &Catalog, row: &Row) -> Result<Option<String>, filament::catalog::Error> {
    let matched = match (&row.brand, &row.product, &row.color) {
        (Some(brand), Some(product), Some(hex)) => catalog.slot_color(brand, product, hex)?,
        _ => None,
    };
    let color = match &matched {
        Some(entry) => Some(entry.color.name.clone()),
        None => row
            .color
            .as_deref()
            .and_then(Family::of_hex)
            .map(|family| family.name().to_string()),
    };
    let material = row
        .material
        .clone()
        .or_else(|| matched.map(|entry| entry.filament.material))
        .map(|material| material_name(&material));
    let words: Vec<String> = color.into_iter().chain(material).collect();
    Ok((!words.is_empty()).then(|| words.join(" ")))
}

#[cfg(test)]
mod tests {
    use super::same_material;

    #[test]
    fn a_material_is_its_own_variants_but_not_another() {
        assert!(same_material("PETG", "PETG-HF"));
        assert!(same_material("pla", "PLA Matte"));
        assert!(!same_material("PLA", "PETG"));
        assert!(!same_material("", "PLA"));
        assert!(
            !same_material("PC", "PCTG"),
            "a word, not its first letters"
        );
        assert!(same_material("PLA-CF", "PLA CF"));
        assert!(same_material("PLA-S", "pla-s"));
        assert!(
            !same_material("PLA", "PLA-S"),
            "a support is not the material it supports"
        );
        assert!(!same_material("PLA-S", "PA-S"));
    }
}
