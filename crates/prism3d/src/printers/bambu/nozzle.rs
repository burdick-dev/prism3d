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

/// A text field, with the placeholders printers send for nothing ("N/A", "-") as none.
fn text<'a>(entry: &'a Value, keys: &[&str]) -> Option<&'a str> {
    keys.iter()
        .find_map(|key| entry.get(*key).and_then(Value::as_str))
        .map(str::trim)
        .filter(|text| !text.is_empty() && *text != "-" && !text.eq_ignore_ascii_case("n/a"))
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

/// The nozzle being fitted, or the one in use, on a printer with a rack.
fn current(device: &Value) -> Option<u64> {
    device.pointer("/nozzle/tar_id").and_then(bits)
}

/// The nozzle an extruder carries: the rack's extruder (0) carries the fitted rack nozzle, and
/// every other extruder its own hotend.
fn carried(device: &Value, extruder: u64) -> u64 {
    match fitted(device) {
        Some(fitted) if extruder == 0 => fitted,
        _ => extruder,
    }
}

/// The rack nozzle on the rack's extruder: `tar_id` when it names a listed rack position, else
/// the one rack entry that says it is mounted, as when `tar_id` names a hotend after a switch.
/// The H2C reports a `tar_id` of no nozzle when none is fitted, and the H3C reports several
/// entries with `stat: 1`, so neither alone is trusted.
fn fitted(device: &Value) -> Option<u64> {
    let listed = |wanted: u64| entries(device).any(|(id, _)| id == wanted);
    current(device)
        .filter(|id| *id >= RACK && listed(*id))
        .or_else(|| {
            let mut mounted = entries(device)
                .filter(|(id, entry)| *id >= RACK && entry.get("stat").and_then(bits) == Some(1));
            match (mounted.next(), mounted.next()) {
                (Some((id, _)), None) => Some(id),
                _ => None,
            }
        })
}

/// The extruder printing: bit 8 of `device.extruder.state` on a printer with two, the only one
/// on a printer with one, and unknown when the printer does not say.
fn printing_extruder(device: &Value) -> Option<u64> {
    let count = device
        .pointer("/extruder/info")
        .and_then(Value::as_array)
        .map_or(0, Vec::len);
    match count {
        0 => None,
        1 => Some(0),
        _ => device
            .pointer("/extruder/state")
            .and_then(bits)
            .map(|state| (state >> 8) & 1),
    }
}

/// Every nozzle the printer lists, for the card's toolheads: the rack in order, then the left and
/// right hotends. A printer that lists fewer than two has no toolheads section.
pub(super) fn rack(device: &Value) -> Vec<Nozzle> {
    let fitted = fitted(device);
    let printing = printing_extruder(device).map(|extruder| carried(device, extruder));
    let mut nozzles: Vec<(u64, Nozzle)> = entries(device)
        .map(|(id, entry)| {
            let label = match id {
                RACK.. => (id - RACK + 1).to_string(),
                0 => "Right".to_string(),
                _ => "Left".to_string(),
            };
            let info = info(entry);
            let in_use = printing == Some(id);
            // A hotend's nozzle is mounted by definition; a rack nozzle is when it is the fitted
            // one, and docked or mounted by its `stat`. Without either, its status is unknown.
            let stat = entry.get("stat").and_then(bits);
            let status = if in_use {
                Some("in_use")
            } else if id < RACK || fitted == Some(id) || stat == Some(1) {
                Some("mounted")
            } else {
                stat.map(|_| "docked")
            };
            let nozzle = Nozzle {
                label,
                diameter: info.diameter,
                color: info.filament_color.clone(),
                active: in_use,
                status: status.map(str::to_string),
                info,
            };
            (id, nozzle)
        })
        .collect();
    if nozzles.len() < 2 {
        return Vec::new();
    }
    nozzles.sort_by_key(|(id, _)| match *id {
        RACK.. => *id,
        hotend => u64::MAX - hotend,
    });
    nozzles.into_iter().map(|(_, nozzle)| nozzle).collect()
}

/// The nozzle on extruder `extruder` (0 the right, 1 the left). On a printer with a rack, the
/// rack's extruder carries whichever rack nozzle is fitted. An entry with nothing to show is none.
pub(super) fn on_extruder(device: &Value, extruder: u64) -> Option<NozzleInfo> {
    let wanted = carried(device, extruder);
    entries(device)
        .find(|(id, _)| *id == wanted)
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

    fn h2c() -> Value {
        json!({"nozzle": {"tar_id": 17, "info": [
            {"id": 0, "type": "HS05", "diameter": "0.4", "wear": 0, "stat": 1},
            {"id": 1, "type": "HS01", "diameter": 0.4, "wear": 128, "tm": 350, "sn": "20D06A611028206",
             "color_m": "D9D9D6FF", "fila_id": "GFG99", "tray_type": "PETG"},
            {"id": 16, "type": "HH01", "diameter": 0.6, "stat": 0},
            {"id": 17, "type": "HS01", "diameter": 0.4, "stat": 1, "color_m": "1F4FBFFF"}
        ]}})
    }

    #[test]
    fn the_rack_lists_each_nozzle_with_its_details_and_status() {
        let rack = rack(&h2c());
        let summary: Vec<_> = rack
            .iter()
            .map(|n| {
                (
                    n.label.as_str(),
                    n.status.as_deref(),
                    n.info.flow.as_deref(),
                )
            })
            .collect();
        assert_eq!(
            summary,
            [
                ("1", Some("docked"), Some("High flow")),
                ("2", Some("mounted"), Some("Standard")),
                ("Left", Some("mounted"), Some("Standard")),
                ("Right", Some("mounted"), Some("Standard")),
            ]
        );
        assert_eq!(rack[1].color.as_deref(), Some("#1F4FBF"));
        assert!(rack.iter().all(|nozzle| !nozzle.active));
    }

    #[test]
    fn each_extruder_carries_its_own_nozzle_and_the_rack_extruder_the_fitted_one() {
        let device = h2c();
        let left = on_extruder(&device, 1).unwrap();
        assert_eq!(left.max_temp, Some(350.0));
        assert_eq!(left.wear, Some(128.0));
        assert_eq!(left.serial.as_deref(), Some("20D06A611028206"));
        assert_eq!(
            (left.filament.as_deref(), left.filament_id.as_deref()),
            (Some("PETG"), Some("GFG99"))
        );
        assert_eq!(left.filament_color.as_deref(), Some("#D9D9D6"));
        let rack_side = on_extruder(&device, 0).unwrap();
        assert_eq!(rack_side.diameter, Some(0.4));
        assert_eq!(rack_side.material.as_deref(), Some("Hardened steel"));
        let without_rack = json!({"nozzle": {"info": [{"id": 0, "type": "HS05"}]}});
        assert_eq!(
            on_extruder(&without_rack, 0).unwrap().material.as_deref(),
            Some("Tungsten carbide")
        );
        let id_only = json!({"nozzle": {"info": [{"id": 0}]}});
        assert_eq!(on_extruder(&id_only, 0), None);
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

    fn in_use(device: &Value) -> Vec<String> {
        rack(device)
            .into_iter()
            .filter(|nozzle| nozzle.active)
            .map(|nozzle| format!("{} {}", nozzle.label, nozzle.status.unwrap_or_default()))
            .collect()
    }

    #[test]
    fn the_nozzle_in_use_is_the_one_on_the_extruder_printing_and_the_fitted_one_stays_mounted() {
        let mut device = h2c();
        device["extruder"] = json!({"state": 0x100, "info": [{"id": 0}, {"id": 1}]});
        assert_eq!(in_use(&device), ["Left in_use"]);
        let fitted = rack(&device).into_iter().find(|n| n.label == "2").unwrap();
        assert_eq!(fitted.status.as_deref(), Some("mounted"));
        device["extruder"]["state"] = json!(0);
        assert_eq!(in_use(&device), ["2 in_use"]);
    }

    #[test]
    fn a_single_extruder_uses_its_fitted_nozzle_and_hotends_alone_use_their_extruder() {
        let h3c = json!({"extruder": {"info": [{"id": 0}]}, "nozzle": {"tar_id": 18, "info": [
            {"id": 16, "diameter": 0.4}, {"id": 17, "diameter": 0.4}, {"id": 18, "diameter": 0.4}
        ]}});
        assert_eq!(in_use(&h3c), ["3 in_use"]);
        let h2d = json!({"extruder": {"state": 0, "info": [{"id": 0}, {"id": 1}]}, "nozzle": {"info": [
            {"id": 0, "diameter": 0.4}, {"id": 1, "diameter": 0.4}
        ]}});
        assert_eq!(in_use(&h2d), ["Right in_use"]);
    }

    #[test]
    fn a_rack_nozzle_without_a_stat_has_no_status_and_a_mounted_one_rides_the_rack_extruder() {
        let device = json!({"extruder": {"state": 0, "info": [{"id": 0}, {"id": 1}]}, "nozzle": {"tar_id": 1, "info": [
            {"id": 0, "diameter": 0.4}, {"id": 1, "diameter": 0.4},
            {"id": 16, "diameter": 0.6}, {"id": 17, "diameter": 0.8, "stat": 1}, {"id": 18, "diameter": 0.4, "stat": 0}
        ]}});
        let status = |label: &str| {
            rack(&device)
                .into_iter()
                .find(|n| n.label == label)
                .unwrap()
                .status
        };
        assert_eq!(status("1"), None);
        assert_eq!(status("2").as_deref(), Some("in_use"));
        assert_eq!(status("3").as_deref(), Some("docked"));
        assert_eq!(on_extruder(&device, 0).unwrap().diameter, Some(0.8));
    }

    #[test]
    fn a_tar_id_naming_no_listed_nozzle_leaves_the_rack_extruder_on_its_hotend() {
        let device = json!({"extruder": {"state": 0, "info": [{"id": 0}, {"id": 1}]}, "nozzle": {"tar_id": 255, "info": [
            {"id": 0, "type": "HS01", "diameter": 0.4, "sn": "N/A"}, {"id": 1, "type": "HS05", "diameter": 0.4},
            {"id": 16, "diameter": 0.4, "stat": 0}, {"id": 17, "diameter": 0.4, "stat": 0}
        ]}});
        let right = on_extruder(&device, 0).unwrap();
        assert_eq!(
            (right.material.as_deref(), right.serial),
            (Some("Hardened steel"), None)
        );
        assert_eq!(in_use(&device), ["Right in_use"]);
    }

    #[test]
    fn several_rack_nozzles_saying_stat_one_are_not_taken_as_the_fitted_one() {
        let device = json!({"extruder": {"info": [{"id": 0}]}, "nozzle": {"info": [
            {"id": 16, "diameter": 0.4, "stat": 0}, {"id": 17, "diameter": 0.4, "stat": 1},
            {"id": 18, "diameter": 0.4, "stat": 0}, {"id": 19, "diameter": 0.4, "stat": 1}
        ]}});
        assert_eq!(on_extruder(&device, 0), None);
        assert!(in_use(&device).is_empty());
    }
}
