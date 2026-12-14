//! 3D Filament Profiles' My Spools export. The CSV has one column per value, the spool's own
//! values in `spool_*` columns. The JSON is the list `GET /api/v1/my/spools` answers, which also
//! has the tag IDs, Bambu Lab's filament ID and `external_id`, and may hold the spool's own values
//! under `spool_properties`.

use std::collections::HashSet;

use super::ImportedSpool;
use super::Refused;
use super::rows::Row;
use super::rows::Table;
use super::rows::label;
use crate::spool::BoughtAs;

/// Values that say nothing about the spool itself: its page on 3D Filament Profiles, and when it
/// was last changed there.
const IGNORED: [&str; 2] = ["spool_url", "updated_at"];

pub(super) fn spools(table: Table) -> Result<Vec<ImportedSpool>, Refused> {
    let needs: [&[&str]; 3] = [&["short_code", "id"], &["brand"], &["color"]];
    let words = "This file is not a My Spools export from 3D Filament Profiles. It needs the \
                 short_code (or id), brand and color columns.";
    table
        .expect(&needs, words)?
        .rows
        .into_iter()
        .map(spool)
        .collect()
}

fn spool(mut row: Row) -> Result<ImportedSpool, Refused> {
    let source_id = row.text(&["short_code", "id"]).ok_or_else(|| {
        Refused::new(format!("{}: the spool has no short_code or id.", row.place))
    })?;
    let (color_name, maker_color_code) = split_color(row.text(&["color"]));
    let (location, used_up) = place(row.text(&["location"]));
    let material = row.text(&["material"]);
    let mut spool = ImportedSpool {
        source_id,
        filament_source_id: row.text(&["filament_id"]),
        bambu_filament_id: row.text(&["bambu_filament_id"]),
        brand: row.text(&["brand"]),
        product: product(material.as_deref(), row.text(&["material_type"])),
        material,
        color_name,
        maker_color_code,
        hexes: row.hexes(&["rgb"])?,
        td: row.decimal(&own("td_value"))?,
        remaining_grams: row.decimal(&["remaining_grams"])?,
        empty_spool_weight_grams: row.decimal(&own("empty_spool_weight"))?,
        bought_as: bought_as(&mut row),
        location,
        used_up,
        price: row.decimal(&own("purchase_price"))?,
        currency: row.text(&own("purchase_currency")),
        bought_on: row.date(&own("purchase_date"))?,
        purchase_link: row.text(&own("purchase_link")),
        purchase_notes: row.text(&own("purchase_notes")),
        notes: row.text(&["notes"]),
        last_dried_on: row.date(&own("last_dried_date"))?,
        nozzle_temp: row.decimal(&temperature("nozzle"))?,
        bed_temp: row.decimal(&temperature("bed"))?,
        pressure_advance: row.decimal(&own("k_value"))?,
        flow_ratio: row.decimal(&own("flow_ratio"))?,
        tag_uids: tags(&mut row),
        ..ImportedSpool::default()
    };
    row.first(&IGNORED);
    spool.extra = row
        .rest()
        .into_iter()
        .map(|(key, value)| (label(&key), value))
        .collect();
    Ok(spool)
}

/// Where a value of the spool's own is, first: its `spool_*` column, the same key under the JSON's
/// `spool_properties`, and, for a value the filament has too, the filament's.
fn own(key: &str) -> [String; 3] {
    [
        format!("spool_{key}"),
        format!("spool_properties.{key}"),
        key.to_string(),
    ]
}

/// Where a temperature of the spool's own is: every spool key, the JSON's short one included,
/// before the filament's.
fn temperature(part: &str) -> [String; 4] {
    let [spool, properties, filament] = own(&format!("preferred_{part}_temp"));
    [
        spool,
        properties,
        format!("spool_properties.{part}_temp"),
        filament,
    ]
}

/// Whether the maker's `line` names the plastic `material` as whole words: `PETG-CF` names
/// `PETG`, and `Sparkle` does not name `PA`.
fn names(line: &str, material: &str) -> bool {
    let line: HashSet<String> = words(line).collect();
    words(material).all(|word| line.contains(&word))
}

/// The words of `text` in lower case, split at anything but a letter, a digit or `+`, so `PLA+`
/// stays `pla+` and `PETG-CF` is `petg` and `cf`.
fn words(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split(|c: char| !(c.is_alphanumeric() || c == '+'))
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
}

/// The product, from the plastic (`material`, such as `PLA`) and the maker's line of it
/// (`material_type`, such as `Basic`): `PLA Basic`. A line that already names the plastic, such
/// as `PETG-CF` for `PETG`, is the product as it is.
fn product(material: Option<&str>, line: Option<String>) -> Option<String> {
    let named = |line: &str| material.is_none_or(|material| names(line, material));
    match line {
        Some(line) if named(&line) => Some(line),
        Some(line) => material.map(|material| format!("{material} {line}")),
        None => material.map(str::to_string),
    }
}

/// The color's name and the maker's code for it, from `Black (41101)`.
fn split_color(color: Option<String>) -> (Option<String>, Option<String>) {
    let Some(color) = color else {
        return (None, None);
    };
    let coded = color
        .strip_suffix(')')
        .and_then(|rest| rest.rsplit_once('('))
        .filter(|(name, code)| {
            !name.trim().is_empty() && !code.is_empty() && code.bytes().all(|b| b.is_ascii_digit())
        });
    match coded {
        Some((name, code)) => (Some(name.trim().to_string()), Some(code.to_string())),
        None => (Some(color), None),
    }
}

/// The place's name and whether the spool is used up, from `Shelf: Name`, a bare `Shelf` (no
/// place), `Empty` (used up), or any other text, kept as written.
fn place(location: Option<String>) -> (Option<String>, bool) {
    let Some(location) = location else {
        return (None, false);
    };
    if location.eq_ignore_ascii_case("empty") {
        return (None, true);
    }
    if location.eq_ignore_ascii_case("shelf") {
        return (None, false);
    }
    let named = location
        .get(..6)
        .filter(|head| head.eq_ignore_ascii_case("shelf:"))
        .map_or(location.as_str(), |_| location[6..].trim());
    ((!named.is_empty()).then(|| named.to_string()), false)
}

/// How the spool was bought, from `Plastic`, `Cardboard` or `Refill`. Another type is kept among
/// the spool's other values.
fn bought_as(row: &mut Row) -> Option<BoughtAs> {
    let keys = ["spool_spool_type", "spool_properties.spool_type"];
    let (key, value) = row.peek(&keys)?;
    let bought_as = match value.to_ascii_lowercase().as_str() {
        "plastic" => BoughtAs::Spool,
        "cardboard" => BoughtAs::Cardboard,
        "refill" => BoughtAs::Refill,
        _ => {
            // Kept where the file has it, among the spool's other values.
            row.rename(&key, "spool_type");
            return None;
        }
    };
    row.first(&keys);
    Some(bought_as)
}

/// The spool's NFC tag UIDs: `other_tag_ids`, then the Bambu Lab tag, without repeats.
fn tags(row: &mut Row) -> Vec<String> {
    let mut tags: Vec<String> = Vec::new();
    let listed = row.text(&["other_tag_ids"]);
    let bambu = row.text(&["spool_properties.bambu_tag_uid", "bambu_tag_id"]);
    for tag in listed.iter().chain(&bambu).flat_map(|list| list.split(',')) {
        let tag = tag.trim();
        if !tag.is_empty() && !tags.iter().any(|known| known == tag) {
            tags.push(tag.to_string());
        }
    }
    tags
}
