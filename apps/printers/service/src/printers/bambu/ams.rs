//! Bambu filament: each AMS unit with its humidity and temperature, the trays in it, and the
//! external spools.

use serde_json::Value;

use super::bypass;
use super::device::hex_color;
use super::device::number;
use super::positions::externals;
use crate::numbers;
use crate::printers::status::Filament;
use crate::printers::status::Slot;
use crate::printers::status::SlotTag;
use crate::printers::status::Unit;

/// The units and every slot. Slots are `None` when the printer reports neither an AMS nor a
/// loaded external spool.
pub(super) fn filament(print: &Value) -> (Vec<Unit>, Option<Vec<Slot>>) {
    let reported = print.pointer("/ams/ams").and_then(Value::as_array);
    let list = reported.map(Vec::as_slice).unwrap_or_default();
    let units = names(list)
        .into_iter()
        .zip(list)
        .map(|(name, unit)| Unit {
            name,
            id: unit_id(unit).and_then(|id| u32::try_from(id).ok()),
            humidity: climate(unit, "humidity_raw"),
            temperature: climate(unit, "temp"),
        })
        .collect();
    let mut slots: Vec<Slot> = list
        .iter()
        .enumerate()
        .flat_map(|(place, unit)| {
            let trays = trays_of(unit);
            let numbers: Vec<usize> = (0..trays.len()).map(|at| number_at(trays, at)).collect();
            let listed = trays.iter().zip(&numbers).map(|(tray, number)| Slot {
                index: *number,
                unit: Some(place),
                ..tray_slot(print, unit, *number, tray)
            });
            let unlisted =
                bypass_only(print, unit, &numbers)
                    .into_iter()
                    .map(move |(number, spool)| Slot {
                        index: number,
                        unit: Some(place),
                        ..spool
                    });
            listed.chain(unlisted).collect::<Vec<_>>()
        })
        .collect();
    slots.extend(external(print));
    let any = reported.is_some() || !slots.is_empty();
    (units, any.then_some(slots))
}

/// A unit's humidity or temperature. The AMS 3H reports none of its own; it reports zones in
/// `zone_info`, and the first that is not the drying zone (the one with two `zone_slots`) stands
/// for the unit.
fn climate(unit: &Value, key: &str) -> Option<f64> {
    unit.get(key).and_then(number).or_else(|| {
        unit.get("zone_info")?
            .as_array()?
            .iter()
            .find(|zone| {
                zone.get("zone_slots")
                    .and_then(Value::as_array)
                    .map(Vec::len)
                    != Some(2)
            })?
            .get(key)
            .and_then(number)
    })
}

/// Each unit by its kind, numbered when a printer has more than one of that kind.
pub(super) fn names(units: &[Value]) -> Vec<String> {
    let kinds: Vec<&str> = units.iter().map(kind).collect();
    let mut seen: Vec<&str> = Vec::new();
    kinds
        .iter()
        .map(|kind| {
            seen.push(kind);
            if kinds.iter().filter(|other| *other == kind).count() > 1 {
                let number = seen.iter().filter(|other| *other == kind).count();
                format!("{kind} {number}")
            } else {
                (*kind).to_string()
            }
        })
        .collect()
}

/// The unit's id, such as 0 for the first AMS or 128 for the first AMS HT.
pub(super) fn unit_id(unit: &Value) -> Option<i32> {
    let id = unit.get("id").and_then(number)?;
    (0.0..=255.0)
        .contains(&id)
        .then(|| numbers::truncated(id))
        .flatten()
}

/// The unit's serial number, when it reports one that is not blank.
pub(super) fn serial(unit: &Value) -> Option<String> {
    unit.get("sn")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|serial| !serial.is_empty())
        .map(str::to_string)
}

/// A unit's or an AMS 3H zone's `info`, a hexadecimal string.
pub(super) fn info(unit: &Value) -> Option<u64> {
    unit.get("info")
        .and_then(Value::as_str)
        .and_then(|hex| u64::from_str_radix(hex, 16).ok())
}

/// Bits 0 to 3 of the unit's `info`, or its id when `info` is missing.
pub(super) fn kind(unit: &Value) -> &'static str {
    let info = info(unit);
    let id = unit
        .get("id")
        .and_then(number)
        .and_then(numbers::truncated::<u64>);
    match (info.map(|info| info & 0xF), id) {
        (Some(2 | 5), _) => "AMS lite",
        (Some(3), _) => "AMS 2 Pro",
        (Some(4), _) | (None, Some(128..=135)) => "AMS HT",
        (Some(6), _) | (None, Some(32)) => "AMS 3H",
        _ => "AMS",
    }
}

pub(super) fn tray_number(tray: &Value) -> Option<usize> {
    let id = tray.get("id").and_then(number)?;
    let index = (0.0..64.0)
        .contains(&id)
        .then(|| numbers::truncated::<usize>(id))
        .flatten()?;
    Some(index + 1)
}

/// The external spools, empty ones included as Places lists them, each with the holder it is on.
fn external(print: &Value) -> Vec<Slot> {
    externals(print)
        .into_iter()
        .map(|holder| Slot {
            holder: Some(holder.key),
            ..slot(holder.spool)
        })
        .enumerate()
        .map(|(position, slot)| Slot {
            index: position + 1,
            external: true,
            ..slot
        })
        .collect()
}

/// A unit's trays as the report lists them.
pub(super) fn trays_of(unit: &Value) -> &[Value] {
    unit.get("tray")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default()
}

/// The slot number of the tray at `at` in `trays`: its own id, or its place in the list.
pub(super) fn number_at(trays: &[Value], at: usize) -> usize {
    tray_number(&trays[at]).unwrap_or(at + 1)
}

/// Whether `unit` is the AMS 3H of an H3C, the one whose slot N feeds PrintTool N: the first AMS
/// 3H in the report.
pub(super) fn is_first_ams_3h(print: &Value, unit: &Value) -> bool {
    print
        .pointer("/ams/ams")
        .and_then(Value::as_array)
        .and_then(|units| units.iter().find(|other| kind(other) == "AMS 3H"))
        .is_some_and(|first| std::ptr::eq(first, unit))
}

/// One tray of a unit, `number` from 1: the spool in it, or in its bypass, for the AMS 3H on an
/// H3C whose tool for that slot is fed from the bypass.
pub(super) fn tray_slot(print: &Value, unit: &Value, number: usize, tray: &Value) -> Slot {
    let bypassed = is_first_ams_3h(print, unit)
        .then(|| bypass::spool_in_bypass(print, number))
        .flatten();
    bypassed.unwrap_or_else(|| slot(tray))
}

/// The slots of an H3C's AMS 3H that it lists no tray for, as a report may leave a tray out,
/// with the slot numbers they are in: the spool in that slot's bypass, or an empty slot, so the
/// nine positions are all there.
pub(super) fn bypass_only(print: &Value, unit: &Value, listed: &[usize]) -> Vec<(usize, Slot)> {
    if !bypass::has_bypass_feeds(print) || !is_first_ams_3h(print, unit) {
        return Vec::new();
    }
    (1..=9)
        .filter(|number| !listed.contains(number))
        .map(|number| {
            let spool = bypass::spool_in_bypass(print, number);
            (number, spool.unwrap_or_default())
        })
        .collect()
}

/// One tray or spool. `remain` is a percentage; outside 1 to 100 it is unknown.
pub(super) fn slot(tray: &Value) -> Slot {
    let text = |key: &str| {
        tray.get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(str::to_string)
    };
    let material = text("tray_type");
    let loaded = material.is_some();
    let filament = Filament {
        name: text("tray_sub_brands"),
        id: text("tray_info_idx"),
        nozzle_min: tray.get("nozzle_temp_min").and_then(number),
        nozzle_max: tray.get("nozzle_temp_max").and_then(number),
        k: tray.get("k").and_then(number),
        ..Filament::default()
    };
    Slot {
        index: 0,
        loaded,
        color: loaded
            .then(|| text("tray_color"))
            .flatten()
            .and_then(|rgba| hex_color(&rgba)),
        material,
        remaining: tray
            .get("remain")
            .and_then(number)
            .filter(|percent| loaded && (1.0..=100.0).contains(percent)),
        filament: (loaded && filament != Filament::default()).then_some(filament),
        tag: loaded.then(|| tag(tray)).flatten(),
        ..Slot::default()
    }
}

/// The spool's tray UUID. Both of a Bambu spool's RFID chips carry the same one, so it names
/// the spool whichever way round it is loaded. A spool without a tag reports zeros.
fn tag(tray: &Value) -> Option<SlotTag> {
    let uuid = tray.get("tray_uuid")?.as_str()?.trim();
    let tagged = !uuid.is_empty() && uuid.chars().any(|c| c != '0');
    tagged.then(|| SlotTag {
        kind: "bambu_rfid".to_string(),
        value: uuid.to_ascii_uppercase(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_tray_is_numbered_from_one_and_only_within_the_trays_a_unit_can_report() {
        assert_eq!(tray_number(&json!({"id": "3"})), Some(4));
        assert_eq!(tray_number(&json!({"id": "63"})), Some(64));
        assert_eq!(tray_number(&json!({"id": "64"})), None);
        assert_eq!(tray_number(&json!({"id": "-1"})), None);
    }

    #[test]
    fn units_carry_their_kind_humidity_and_temperature_and_slots_name_their_unit() {
        let print = json!({"ams": {"ams": [
            {"id": "0", "info": "1003", "humidity_raw": "34", "temp": "21.9", "tray": [
                {"id": "0", "tray_type": "PLA", "tray_color": "1F4FBFFF", "remain": 94, "tray_sub_brands": "PLA Basic",
                 "tray_info_idx": "GFA00", "nozzle_temp_min": "190", "nozzle_temp_max": "230", "k": 0.02},
                {"id": "1", "tray_type": "", "tray_color": "00000000", "remain": 0}
            ]},
            {"id": "1", "info": "1003", "tray": [{"id": "0", "tray_type": "PETG", "tray_color": "FF8800FF", "remain": -1}]},
            {"id": "128", "tray": [{"id": "0", "tray_type": "ABS", "tray_color": "000000FF"}]}
        ]}});
        let (units, slots) = filament(&print);
        let names: Vec<_> = units.iter().map(|u| u.name.as_str()).collect();
        assert_eq!(names, ["AMS 2 Pro 1", "AMS 2 Pro 2", "AMS HT"]);
        assert_eq!(
            (units[0].humidity, units[0].temperature),
            (Some(34.0), Some(21.9))
        );
        let slots = slots.unwrap();
        assert_eq!(
            (slots[0].unit, slots[0].index, slots[0].remaining),
            (Some(0), 1, Some(94.0))
        );
        let blue = slots[0].filament.as_ref().unwrap();
        assert_eq!(
            (blue.name.as_deref(), blue.id.as_deref(), blue.k),
            (Some("PLA Basic"), Some("GFA00"), Some(0.02))
        );
        assert_eq!(
            (blue.nozzle_min, blue.nozzle_max),
            (Some(190.0), Some(230.0))
        );
        assert!(!slots[1].loaded);
        assert_eq!(
            (slots[1].color.as_deref(), slots[1].filament.as_ref()),
            (None, None)
        );
        assert_eq!((slots[2].unit, slots[2].remaining), (Some(1), None));
        assert_eq!(slots[3].unit, Some(2));
    }

    #[test]
    fn every_external_spool_is_listed_empty_or_not_and_vir_slot_wins() {
        let print = json!({
            "vt_tray": {"id": "254", "tray_type": "TPU"},
            "vir_slot": [{"id": "255", "tray_type": ""}, {"id": "254", "tray_type": "PETG", "tray_color": "00AE42FF"}]
        });
        let (units, slots) = filament(&print);
        assert!(units.is_empty());
        let slots = slots.unwrap();
        assert_eq!(slots.len(), 2);
        assert!(
            slots
                .iter()
                .all(|slot| slot.external && slot.unit.is_none())
        );
        assert_eq!(
            (slots[0].index, slots[0].loaded, slots[0].holder.as_deref()),
            (1, false, Some("external:255"))
        );
        assert_eq!(
            (slots[1].index, slots[1].material.as_deref()),
            (2, Some("PETG"))
        );
        let empty = filament(&json!({"vt_tray": {"tray_type": ""}})).1.unwrap();
        assert_eq!(
            (empty.len(), empty[0].loaded, empty[0].holder.as_deref()),
            (1, false, Some("external"))
        );
    }

    #[test]
    fn a_tagged_spool_carries_its_tray_uuid_and_an_untagged_one_none() {
        let print = json!({"ams": {"ams": [{"id": "0", "tray": [
            {"id": "0", "tray_type": "PLA", "tray_uuid": "a1b2c3d4e5f60718293a4b5c6d7e8f90"},
            {"id": "1", "tray_type": "PETG", "tray_uuid": "00000000000000000000000000000000"},
            {"id": "2", "tray_type": "", "tray_uuid": "a1b2c3d4e5f60718293a4b5c6d7e8f91"}
        ]}]}});
        let slots = filament(&print).1.unwrap();
        let tag = slots[0].tag.as_ref().unwrap();
        assert_eq!(
            (tag.kind.as_str(), tag.value.as_str()),
            ("bambu_rfid", "A1B2C3D4E5F60718293A4B5C6D7E8F90")
        );
        assert_eq!((slots[1].tag.as_ref(), slots[2].tag.as_ref()), (None, None));
    }

    #[test]
    fn an_ams_lite_is_named_by_its_info_and_an_ams_3h_by_its_id() {
        let print = json!({"ams": {"ams": [{"id": "0", "info": "2002", "tray": []}, {"id": "32", "tray": []}]}});
        let names: Vec<_> = filament(&print)
            .0
            .into_iter()
            .map(|unit| unit.name)
            .collect();
        assert_eq!(names, ["AMS lite", "AMS 3H"]);
    }

    #[test]
    fn an_ams_3h_takes_its_humidity_and_temperature_from_its_storage_zone() {
        let print = json!({"ams": {"ams": [{"id": "32", "tray": [], "zone_info": [
            {"zone_slots": [0, 1], "humidity_raw": "12", "temp": "55"},
            {"zone_slots": [2, 3, 4, 5, 6, 7, 8], "humidity_raw": "38", "temp": "24.5"}
        ]}]}});
        let unit = &filament(&print).0[0];
        assert_eq!((unit.humidity, unit.temperature), (Some(38.0), Some(24.5)));
    }
}
