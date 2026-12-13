//! What the slicer planned a Bambu job to use, and which AMS position or external holder feeds each
//! of its filaments (#12).
//!
//! The grams are `used_g` for each `filament` of the plate in the 3MF's `Metadata/slice_info.config`.
//! A filament's `id` counts the project's filaments from 1. The printer's report says which spot
//! feeds each in `print.mapping`: one value for each project filament, in that order, written as
//! `unit << 8 | tray`, with `0xFFFF` for a filament the plate does not use and units 254 and 255
//! for the external holders. A filament with no mapping value, or one naming a spot the report
//! does not list, feeds nowhere: nothing is guessed. The one exception is a printer with no AMS and
//! a single external holder, which can only feed from that holder.

use serde_json::Value;

use crate::printers::status::Feed;
use crate::printers::status::Position;
use crate::printers::status::PrinterStatus;

/// A value in `mapping` for a project filament the plate does not use.
const UNUSED: u64 = 0xFFFF;

/// The most grams one spot may be planned to feed. More is no real print, and would not fit what
/// the filament service stores.
const MAX_GRAMS: f64 = 100_000.0;

/// The grams one job's plate planned for each project filament it uses, by the filament's id.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Planned {
    pub job: String,
    /// The printer's own id for the job, when it gave one.
    pub job_id: Option<String>,
    pub plate: u32,
    pub grams: Vec<(u32, f64)>,
}

impl Planned {
    /// Whether this is the plan for the job `status` reports, on `plate`: the same name and plate,
    /// and the same printer's id for the job, so a reprint of the same file is another job.
    pub fn fits(&self, status: &PrinterStatus, plate: u32) -> bool {
        status.job_name.as_deref().map(str::trim) == Some(self.job.as_str())
            && status.job_id == self.job_id
            && plate == self.plate
    }
}

/// The grams the plate numbered `plate` plans for each filament, from `slice_info.config`. A 3MF
/// with one plate is that plate whatever its number; with several, only the numbered one counts.
pub(super) fn planned(xml: &str, plate: u32) -> Option<Vec<(u32, f64)>> {
    let document = roxmltree::Document::parse(xml).ok()?;
    let plates: Vec<_> = document
        .descendants()
        .filter(|node| node.has_tag_name("plate"))
        .collect();
    let numbered = |node: &roxmltree::Node| {
        node.children().any(|child| {
            child.has_tag_name("metadata")
                && child.attribute("key") == Some("index")
                && child.attribute("value").and_then(|v| v.trim().parse().ok()) == Some(plate)
        })
    };
    let chosen = match plates.as_slice() {
        [only] => *only,
        several => *several.iter().find(|node| numbered(node))?,
    };
    let grams = chosen
        .children()
        .filter(|node| node.has_tag_name("filament"))
        .filter_map(|node| {
            let id = node.attribute("id")?.trim().parse().ok()?;
            let grams: f64 = node.attribute("used_g")?.trim().parse().ok()?;
            (grams.is_finite() && grams > 0.0 && grams <= MAX_GRAMS).then_some((id, grams))
        })
        .collect();
    Some(grams)
}

/// Puts on `status` the spots that feed its job, when `planned` is for that job and plate.
pub(super) fn attach(status: &mut PrinterStatus, print: &Value, plate: u32, planned: &Planned) {
    if !planned.fits(status, plate) {
        return;
    }
    let Some(readings) = status.readings.as_mut() else {
        return;
    };
    let positions = readings.positions.as_deref().unwrap_or_default();
    readings.feeds = feeds(print, positions, &planned.grams);
}

/// Each spot that feeds a planned filament, with the grams planned from it.
fn feeds(print: &Value, positions: &[Position], planned: &[(u32, f64)]) -> Vec<Feed> {
    let mapping = print.get("mapping").and_then(Value::as_array);
    let mut feeds: Vec<Feed> = Vec::new();
    for &(id, grams) in planned {
        let spot = match mapping {
            Some(mapping) => mapped(mapping, id, positions),
            None => only_holder(positions, planned),
        };
        let Some(spot) = spot else { continue };
        match feeds
            .iter_mut()
            .find(|feed| feed.holder == spot.holder && feed.position == spot.position)
        {
            Some(feed) => feed.grams += grams,
            None => feeds.push(Feed {
                holder: spot.holder.clone(),
                position: spot.position,
                grams,
            }),
        }
    }
    feeds.retain(|feed| feed.grams <= MAX_GRAMS);
    feeds
}

/// The spot the mapping names for the project filament `id`.
fn mapped<'a>(mapping: &[Value], id: u32, positions: &'a [Position]) -> Option<&'a Position> {
    let index = usize::try_from(id.checked_sub(1)?).ok()?;
    let value = match mapping.get(index)? {
        Value::Number(number) => number.as_u64()?,
        Value::String(text) => text.trim().parse().ok()?,
        _ => return None,
    };
    if value >= UNUSED {
        return None;
    }
    let (unit, tray) = (value >> 8, value & 0xFF);
    if matches!(unit, 254 | 255) {
        let key = format!("external:{unit}");
        let externals: Vec<&Position> = positions.iter().filter(|p| p.unit_id.is_none()).collect();
        return match externals.as_slice() {
            [one] if one.holder == "external" => Some(*one),
            several => several.iter().copied().find(|p| p.holder == key),
        };
    }
    positions.iter().find(|p| {
        p.unit_id.and_then(|unit| u64::try_from(unit).ok()) == Some(unit)
            && u64::try_from(p.position).ok() == Some(tray + 1)
    })
}

/// A printer with no AMS and one external holder feeds a plate of one filament from that holder.
fn only_holder<'a>(positions: &'a [Position], planned: &[(u32, f64)]) -> Option<&'a Position> {
    if planned.len() != 1 || positions.iter().any(|p| p.unit_id.is_some()) {
        return None;
    }
    match positions {
        [only] => Some(only),
        _ => None,
    }
}

#[cfg(test)]
#[path = "slicer_tests.rs"]
mod tests;
