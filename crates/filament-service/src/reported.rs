//! What a printer reports in a spot that differs from the spool placed there (ADR 0019; Figma
//! 230:2426, "Reported Orange PETG here"). A spool without a tag the printer reads cannot be moved
//! by a report, so when the printer reports a different material or color in its spot, nothing
//! moves and Places shows what the printer reported. It is worked out when Places is read, never
//! stored.

use std::collections::HashMap;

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

/// A spot whose report differs from the spool placed there, or that has none.
#[derive(Debug, Serialize)]
pub struct Reported {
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
    kind: String,
    position: i32,
    material: Option<String>,
    color: Option<String>,
    brand: Option<String>,
    product: Option<String>,
    rfid_tag: Option<serde_json::Value>,
    /// The spools without a printer's tag placed in the spot, each with its values.
    spools: Vec<sqlx::types::Json<Stored>>,
    /// Whether a spool with a printer's tag is placed in the spot, which the printer's report
    /// not naming that tag does not doubt.
    tagged_here: bool,
}

/// Each AMS or external holder's spots whose report differs from every untagged spool placed
/// there or with none, by place.
pub async fn by_place(
    pool: &PgPool,
    catalog: &Catalog,
) -> Result<HashMap<Uuid, Vec<Reported>>, Failure> {
    // A spot reporting a spool without a tag, or with one no spool here has, and the untagged
    // spools placed in it.
    let rows: Vec<Row> = sqlx::query_as(concat!(
        "select p.id as place_id, p.kind, pp.position, pp.material, pp.color, pp.brand, \
         pp.product, case when pp.tag_kind is not null and btrim(pp.tag) <> '' then \
           jsonb_strip_nulls(jsonb_build_object('printer', pp.printer_id, 'kind', pp.tag_kind, \
             'value', upper(btrim(pp.tag)), 'unit_id', pp.unit_id, \
             'slot', case when pp.unit_id is not null then pp.position end, \
             'holder', case when pp.unit_id is null then pp.holder end)) end as rfid_tag, \
         array(select ",
        stored!(),
        " from spools s where s.place_id = p.id and s.archived_at is null \
             and (s.catalog_id is not null or s.details is not null) \
             and s.position is not distinct from (case when p.kind = 'ams' then pp.position end) \
             and not exists (select 1 from spool_tags t where t.spool_id = s.id \
                 and t.released_at is null and t.kind <> 'nfc') \
             order by s.number) as spools, \
         exists (select 1 from spools s join spool_tags t on t.spool_id = s.id \
             where s.place_id = p.id and s.archived_at is null \
             and s.position is not distinct from (case when p.kind = 'ams' then pp.position end) \
             and t.released_at is null and t.kind <> 'nfc') as tagged_here \
         from printer_positions pp ",
        report_place!(),
        " where pp.attached and pp.loaded and not exists (select 1 from spool_tags t \
             join spools s on s.id = t.spool_id where t.kind = pp.tag_kind \
             and t.value = upper(btrim(pp.tag)) and t.released_at is null \
             and s.archived_at is null) \
         order by p.id, pp.position",
    ))
    .fetch_all(pool)
    .await?;
    let mut found: HashMap<Uuid, Vec<Reported>> = HashMap::new();
    for row in rows {
        // Even matching material and color cannot identify which physical spool has this tag.
        if row.rfid_tag.is_none()
            && ((row.spools.is_empty() && row.tagged_here) || matches_one(&row))
        {
            continue;
        }
        let filament = match filament(catalog, &row)? {
            Some(name) => name,
            None if row.rfid_tag.is_some() => "an unknown RFID tag".to_string(),
            None => continue,
        };
        found.entry(row.place_id).or_default().push(Reported {
            position: (row.kind == "ams").then_some(row.position),
            filament,
            rfid_tag: row.rfid_tag,
        });
    }
    Ok(found)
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
