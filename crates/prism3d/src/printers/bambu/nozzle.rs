//! Bambu nozzles. The H2 and H3 printers describe each nozzle in `device.nozzle.info`: ids 0 and
//! 1 are the right and left hotends, and 16 upwards are positions in the nozzle rack. Older
//! printers give only `nozzle_type` and `nozzle_diameter` for their one nozzle.
//!
//! Field names differ between models (the H2C's `tm`, `sn`, `color_m`, and `fila_id` are the
//! H2D's `max_temp`, `serial_number`, `filament_colour`, and `filament_id`), so both are read.

use serde_json::Value;

use super::device::bits;
use super::device::hex_color;
use super::device::number;
use crate::printers::status::Nozzle;
use crate::printers::status::NozzleInfo;

/// The first rack position's id.
const RACK: u64 = 16;

/// The first of `keys` that holds text, passing over the placeholders printers send for nothing
/// ("N/A", "-").
fn text<'a>(entry: &'a Value, keys: &[&str]) -> Option<&'a str> {
    keys.iter()
        .filter_map(|key| entry.get(*key).and_then(Value::as_str))
        .map(str::trim)
        .find(|text| !text.is_empty() && *text != "-" && !text.eq_ignore_ascii_case("n/a"))
}

/// One `device.nozzle.info` entry.
fn info(entry: &Value) -> NozzleInfo {
    let code = text(entry, &["type"]);
    NozzleInfo {
        diameter: entry
            .get("diameter")
            .and_then(number)
            .filter(|mm| *mm > 0.0),
        material: code.and_then(material),
        flow: code.and_then(flow),
        wear: entry.get("wear").and_then(number),
        max_temp: ["max_temp", "tm"]
            .iter()
            .find_map(|key| entry.get(*key).and_then(number))
            .filter(|degrees| *degrees > 0.0),
        serial: text(entry, &["serial_number", "sn"]).map(str::to_string),
        filament: text(entry, &["filament_type", "tray_type"]).map(str::to_string),
        filament_id: text(entry, &["filament_id", "fila_id"]).map(str::to_string),
        filament_color: text(entry, &["filament_colour", "color_m"]).and_then(hex_color),
    }
}

/// The nozzle material from a type: a name such as `hardened_steel`, a code such as `HS01`
/// whose last two digits name the material, or the two digits alone.
pub(super) fn material(code: &str) -> Option<String> {
    let lower = code.to_ascii_lowercase();
    let named = [
        ("hardened", "Hardened steel"),
        ("stainless", "Stainless steel"),
        ("tungsten", "Tungsten carbide"),
    ]
    .iter()
    .find(|(word, _)| lower.contains(word))
    .map(|(_, name)| *name);
    let digits = if code.len() >= 4 {
        code.get(2..4)
    } else {
        Some(code)
    };
    let coded = match digits {
        Some("00") => Some("Stainless steel"),
        Some("01") => Some("Hardened steel"),
        Some("05") => Some("Tungsten carbide"),
        _ => None,
    };
    named.or(coded).map(str::to_string)
}

/// `HH` codes are high flow and `HS` codes standard; a plain name says nothing about flow.
fn flow(code: &str) -> Option<String> {
    let code = code.to_ascii_uppercase();
    if code.starts_with("HH") {
        Some("High flow".to_string())
    } else if code.starts_with("HS") {
        Some("Standard".to_string())
    } else {
        None
    }
}

fn entries(device: &Value) -> impl Iterator<Item = (u64, &Value)> {
    device
        .pointer("/nozzle/info")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|entry| Some((entry.get("id").and_then(bits)?, entry)))
}

pub(super) fn extruder_count(device: &Value) -> usize {
    device
        .pointer("/extruder/info")
        .and_then(Value::as_array)
        .map_or(0, Vec::len)
}

/// The extruder printing: bits 4 to 7 of `device.extruder.state` on a printer with two (bits 8 to
/// 11 are the extruder it is switching to), the only one on a printer with one, and unknown when
/// the printer does not say. This follows Bambu Studio's reading of the field.
pub(super) fn current_extruder(device: &Value) -> Option<u64> {
    match extruder_count(device) {
        0 => None,
        1 => Some(0),
        _ => device
            .pointer("/extruder/state")
            .and_then(bits)
            .map(|state| (state >> 4) & 0xF),
    }
}

/// Every nozzle the printer lists, for the card's toolheads. An entry's `id` says where it is:
/// below 16 it is on the extruder with that index, and from 16 it sits in the rack at position
/// `id - 15`. A nozzle on an extruder keeps its rack position in `addr_id`. `stat` is a bitfield of
/// health and filament flags, not where the nozzle is, so it is not read for status. A printer
/// that lists fewer than two nozzles has no toolheads section.
pub(super) fn rack(device: &Value) -> Vec<Nozzle> {
    let pair = extruder_count(device) > 1;
    let printing = current_extruder(device);
    let mut nozzles: Vec<(u64, Nozzle)> = entries(device)
        .map(|(id, entry)| {
            let home = entry.get("addr_id").and_then(bits).map(|slot| slot + RACK);
            // Hotends sort after the rack; a single extruder's nozzle sorts at its rack position.
            let (label, order) = match id {
                RACK.. => ((id - RACK + 1).to_string(), id),
                0 if pair => ("Right".to_string(), u64::MAX),
                _ if pair => ("Left".to_string(), u64::MAX - 1),
                _ => match home {
                    Some(home) => ((home - RACK + 1).to_string(), home),
                    None => ("Nozzle".to_string(), u64::MAX),
                },
            };
            let status = if id >= RACK {
                "docked"
            } else if printing == Some(id) {
                "in_use"
            } else {
                "mounted"
            };
            let info = info(entry);
            let nozzle = Nozzle {
                label,
                diameter: info.diameter,
                color: info.filament_color.clone(),
                active: status == "in_use",
                status: Some(status.to_string()),
                info,
            };
            (order, nozzle)
        })
        .collect();
    if nozzles.len() < 2 {
        return Vec::new();
    }
    nozzles.sort_by_key(|(order, _)| *order);
    nozzles.into_iter().map(|(_, nozzle)| nozzle).collect()
}

/// The nozzle on extruder `extruder`: the entry whose `id` is that extruder's index. None when no
/// nozzle is on it, as after a rack printer returns its hotend, or when the entry has nothing to show.
pub(super) fn on_extruder(device: &Value, extruder: u64) -> Option<NozzleInfo> {
    entries(device)
        .find(|(id, _)| *id == extruder)
        .map(|(_, entry)| info(entry))
        .filter(|nozzle| *nozzle != NozzleInfo::default())
}

/// An older printer's one nozzle, from the top of its report.
pub(super) fn top_level(print: &Value) -> Option<NozzleInfo> {
    let code = print.get("nozzle_type").and_then(Value::as_str);
    let nozzle = NozzleInfo {
        diameter: print
            .get("nozzle_diameter")
            .and_then(number)
            .filter(|mm| *mm > 0.0),
        material: code.and_then(material),
        flow: code.and_then(flow),
        ..NozzleInfo::default()
    };
    (nozzle != NozzleInfo::default()).then_some(nozzle)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn nozzle_types_name_their_material_and_flow() {
        assert_eq!(
            material("hardened_steel").as_deref(),
            Some("Hardened steel")
        );
        assert_eq!(material("HS01").as_deref(), Some("Hardened steel"));
        assert_eq!(material("HH05").as_deref(), Some("Tungsten carbide"));
        assert_eq!(material("00").as_deref(), Some("Stainless steel"));
        assert_eq!(material("XX"), None);
        assert_eq!(flow("HH01").as_deref(), Some("High flow"));
        assert_eq!(flow("HS00").as_deref(), Some("Standard"));
        assert_eq!(flow("hardened_steel"), None);
    }

    /// An H2C printing on its right extruder: current extruder 0 in bits 4 to 7, switching to
    /// none. Its right extruder carries the nozzle from rack position 5; positions 1 and 2 hold
    /// nozzles. The rack nozzles' `stat` flags say nothing about where they are.
    fn h2c() -> Value {
        json!({"extruder": {"state": 0x0002, "info": [{"id": 0}, {"id": 1}]}, "nozzle": {"tar_id": 255, "info": [
            {"id": 0, "addr_id": 4, "type": "HS01", "diameter": 0.4, "wear": 128, "tm": 350,
             "sn": "20D06A611028206", "color_m": "D9D9D6FF", "fila_id": "GFG99", "tray_type": "PETG"},
            {"id": 1, "type": "HS05", "diameter": "0.4", "wear": 0, "sn": "N/A"},
            {"id": 16, "type": "HH01", "diameter": 0.6, "stat": 1},
            {"id": 17, "type": "HS01", "diameter": 0.4, "stat": 0, "color_m": "1F4FBFFF"}
        ]}})
    }

    #[test]
    fn the_rack_lists_docked_nozzles_by_position_and_the_hotends_by_side() {
        let rack = rack(&h2c());
        let summary: Vec<_> = rack
            .iter()
            .map(|n| (n.label.as_str(), n.status.as_deref(), n.active))
            .collect();
        assert_eq!(
            summary,
            [
                ("1", Some("docked"), false),
                ("2", Some("docked"), false),
                ("Left", Some("mounted"), false),
                ("Right", Some("in_use"), true),
            ]
        );
        assert_eq!(rack[0].info.flow.as_deref(), Some("High flow"));
        assert_eq!(rack[1].color.as_deref(), Some("#1F4FBF"));
    }

    #[test]
    fn each_extruder_carries_the_nozzle_whose_id_is_its_index() {
        let device = h2c();
        let right = on_extruder(&device, 0).unwrap();
        assert_eq!((right.max_temp, right.wear), (Some(350.0), Some(128.0)));
        assert_eq!(right.serial.as_deref(), Some("20D06A611028206"));
        assert_eq!(
            (right.filament.as_deref(), right.filament_id.as_deref()),
            (Some("PETG"), Some("GFG99"))
        );
        assert_eq!(right.filament_color.as_deref(), Some("#D9D9D6"));
        let left = on_extruder(&device, 1).unwrap();
        assert_eq!(
            (left.material.as_deref(), left.serial),
            (Some("Tungsten carbide"), None)
        );
        assert_eq!(
            on_extruder(&json!({"nozzle": {"info": [{"id": 0}]}}), 0),
            None
        );
    }

    #[test]
    fn a_placeholder_under_one_key_gives_way_to_the_next() {
        let nozzle =
            info(&json!({"serial_number": "N/A", "sn": "20D06A611028206", "filament_id": " - "}));
        assert_eq!(nozzle.serial.as_deref(), Some("20D06A611028206"));
        assert_eq!(nozzle.filament_id, None);
    }

    #[test]
    fn the_extruder_printing_is_read_from_bits_4_to_7_and_not_the_switch_target() {
        let switching_to_left =
            json!({"extruder": {"state": 0x0102, "info": [{"id": 0}, {"id": 1}]}});
        assert_eq!(current_extruder(&switching_to_left), Some(0));
        let on_left = json!({"extruder": {"state": 0x0112, "info": [{"id": 0}, {"id": 1}]}});
        assert_eq!(current_extruder(&on_left), Some(1));
        assert_eq!(
            current_extruder(&json!({"extruder": {"info": [{"id": 0}]}})),
            Some(0)
        );
        assert_eq!(current_extruder(&json!({})), None);
    }

    #[test]
    fn an_h3c_between_jobs_has_every_nozzle_docked_and_none_on_its_extruder() {
        let docked: Vec<_> = (16..25)
            .map(|id| json!({"id": id, "diameter": 0.4, "stat": id % 2}))
            .collect();
        let idle =
            json!({"extruder": {"info": [{"id": 0}]}, "nozzle": {"tar_id": 255, "info": docked}});
        assert!(
            rack(&idle)
                .iter()
                .all(|n| n.status.as_deref() == Some("docked"))
        );
        assert_eq!(rack(&idle).len(), 9);
        assert_eq!(on_extruder(&idle, 0), None);
    }

    #[test]
    fn an_h3c_printing_shows_its_mounted_nozzle_at_its_rack_position_in_use() {
        let mut info: Vec<_> = (16..25)
            .filter(|id| *id != 18)
            .map(|id| json!({"id": id, "diameter": 0.4}))
            .collect();
        info.push(json!({"id": 0, "addr_id": 2, "diameter": 0.6, "type": "HH01"}));
        let printing = json!({"extruder": {"info": [{"id": 0}]}, "nozzle": {"info": info}});
        let rack = rack(&printing);
        let third = rack.iter().find(|n| n.label == "3").unwrap();
        assert_eq!(
            (third.status.as_deref(), third.active, third.diameter),
            (Some("in_use"), true, Some(0.6))
        );
        assert_eq!(rack.iter().position(|n| n.label == "3"), Some(2));
        assert_eq!(
            on_extruder(&printing, 0).unwrap().flow.as_deref(),
            Some("High flow")
        );
    }

    #[test]
    fn an_older_printer_describes_its_one_nozzle_at_the_top_of_its_report() {
        let nozzle =
            top_level(&json!({"nozzle_type": "hardened_steel", "nozzle_diameter": "0.4"})).unwrap();
        assert_eq!(
            (nozzle.diameter, nozzle.material.as_deref()),
            (Some(0.4), Some("Hardened steel"))
        );
        assert_eq!(top_level(&json!({})), None);
    }
}
