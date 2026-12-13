//! Spoolman's spool export, `GET /api/v1/export/spools?fmt=csv|json&allow_archived=true`
//! (Spoolman 0.21 or later). CSV and JSON have the same flat keys: the spool's own, such as
//! `used_weight`, its filament's as `filament.*`, the filament's maker's as `filament.vendor.*`,
//! and extra fields as `extra.*`, each holding its value as JSON.

use rust_decimal::Decimal;
use serde_json::Value;

use super::ImportedSpool;
use super::Refused;
use super::rows::Row;
use super::rows::Table;
use super::rows::label;

/// Keys that say nothing a person would keep: Spoolman's own IDs for the filament and maker,
/// when it registered them, and tags that name the filament rather than this spool.
const IGNORED: [&str; 6] = [
    "filament_id",
    "filament.vendor_id",
    "filament.vendor.id",
    "filament.registered",
    "filament.vendor.registered",
    "filament.tags",
];

/// What a spreadsheet would read as a formula. From 0.26, Spoolman writes a `'` before a CSV text
/// value starting with one of these.
const FORMULA_STARTS: [char; 6] = ['=', '+', '-', '@', '\t', '\r'];

pub(super) fn spools(table: Table) -> Result<Vec<ImportedSpool>, Refused> {
    let needs: [&[&str]; 3] = [&["id"], &["used_weight"], &["filament"]];
    let words = "This file is not a spool export from Spoolman. It needs the id, used_weight and \
                 filament columns.";
    let mut table = table.expect(&needs, words)?;
    table.map_csv_values(unquoted);
    table.rows.into_iter().map(spool).collect()
}

fn spool(mut row: Row) -> Result<ImportedSpool, Refused> {
    let source_id = row
        .text(&["id"])
        .ok_or_else(|| Refused::new(format!("{}: the spool has no id.", row.place)))?;
    let net_weight = row.decimal(&["initial_weight"])?;
    let filament_weight = row.decimal(&["filament.weight"])?;
    let used = row.decimal(&["used_weight"])?;
    let remaining = match row.decimal(&["remaining_weight"])? {
        Some(remaining) => Some(remaining),
        None => net_weight
            .or(filament_weight)
            .zip(used)
            .map(|(full, used)| {
                full.checked_sub(used)
                    .map(|left| left.max(Decimal::ZERO))
                    .ok_or_else(|| {
                        Refused::new(format!(
                            "{}: used_weight {used} cannot be taken from {full}.",
                            row.place
                        ))
                    })
            })
            .transpose()?,
    };
    let mut spool = ImportedSpool {
        source_id,
        filament_source_id: row.text(&["filament.id"]),
        brand: row.text(&["filament.vendor.name"]),
        product: row.text(&["filament.name"]),
        material: row.text(&["filament.material"]),
        hexes: row.hexes(&["filament.multi_color_hexes", "filament.color_hex"])?,
        diameter_mm: row.decimal(&["filament.diameter"])?,
        density: row.decimal(&["filament.density"])?,
        net_weight_grams: net_weight.or(filament_weight),
        remaining_grams: remaining,
        empty_spool_weight_grams: row.decimal(&[
            "spool_weight",
            "filament.spool_weight",
            "filament.vendor.empty_spool_weight",
        ])?,
        location: row.text(&["location"]),
        used_up: row.flag("archived")?,
        price: row.decimal(&["price", "filament.price"])?,
        notes: row.text(&["comment"]),
        nozzle_temp: row.decimal(&["filament.settings_extruder_temp"])?,
        bed_temp: row.decimal(&["filament.settings_bed_temp"])?,
        lot: row.text(&["lot_nr"]),
        tag_uids: row
            .text(&["tags"])
            .map(|tags| split_list(&tags))
            .unwrap_or_default(),
        ..ImportedSpool::default()
    };
    row.first(&IGNORED);
    spool.extra = row.rest().into_iter().filter_map(extra).collect();
    Ok(spool)
}

/// A value left over as a label and its text. An extra field's value is JSON, such as `"abc"`
/// for the text abc: it is decoded, and one that is null or blank is left out.
fn extra((key, value): (String, String)) -> Option<(String, String)> {
    let value = if is_extra(&key) {
        decoded(value)
    } else {
        value
    };
    (!value.is_empty()).then(|| (label(&key), value))
}

/// Whether `key` is an extra field of the spool, its filament or its maker.
fn is_extra(key: &str) -> bool {
    key == "extra" || key.starts_with("extra.") || key.contains(".extra.")
}

/// An extra field's JSON value as text: a string without its quotes, null as nothing, and any
/// other value as JSON. Text that is not JSON is kept as written.
fn decoded(value: String) -> String {
    match serde_json::from_str::<Value>(&value) {
        Ok(Value::String(text)) => text.trim().to_string(),
        Ok(Value::Null) => String::new(),
        Ok(other) => other.to_string(),
        Err(_) => value,
    }
}

/// The value without the `'` Spoolman put before one a spreadsheet would read as a formula.
fn unquoted(value: &str) -> String {
    match value.strip_prefix('\'') {
        Some(rest) if rest.starts_with(FORMULA_STARTS) => rest.to_string(),
        _ => value.to_string(),
    }
}

fn split_list(list: &str) -> Vec<String> {
    list.split(',')
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .map(str::to_string)
        .collect()
}
