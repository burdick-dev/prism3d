//! Bambu fans and the air duct, read and set as Bambu Studio does.
//!
//! Printers with an air duct (the H2 and H3 series) list their fans in `device.airduct.parts`:
//! the fan's id in bits 4 to 11 of `id` (bits 0 to 3 are 0 for a fan), and its percentage in the
//! low byte of `state`. Each of the duct's modes (`modeList`) names the fans a person controls
//! in it (`ctrl`); the firmware runs the rest. Older printers send `fan_gear` (a byte per fan) or
//! 0 to 15 steps per fan, for the part (1), auxiliary (2), and chamber (3) fans.

use serde_json::Value;
use serde_json::json;

use super::device::bits;
use super::device::number;
use crate::printers::protocol::ControlError;
use crate::printers::status::AirDuct;
use crate::printers::status::Fan;

/// The fans shown, by id. Others, such as the heatbreak and board fans, are the firmware's.
const NAMES: [(u64, &str); 6] = [
    (1, "Part"),
    (2, "Auxiliary"),
    (3, "Chamber"),
    (6, "Heating"),
    (10, "Auxiliary 2"),
    (15, "Chamber"),
];

/// The fans a person sets on a printer whose air duct lists no modes, as Bambu Studio assumes.
const LEGACY: [u64; 4] = [1, 2, 3, 10];

/// The air duct modes a person may switch to: cooling and heating. Bambu Studio hides exhaust
/// (2), and the H2 printers offer only these two.
const MODES: [u8; 2] = [0, 1];

fn duct(print: &Value) -> Option<&Value> {
    print.pointer("/device/airduct")
}

/// The id packed into bits 4 to 11 of a part's `id`, or of an entry in a mode's `ctrl`.
fn packed(value: &Value) -> Option<u64> {
    Some((bits(value)? >> 4) & 0xFF)
}

/// Each fan in the duct, as its id and percentage.
fn parts(print: &Value) -> Vec<(u64, f64)> {
    duct(print)
        .and_then(|duct| duct.get("parts"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|part| {
            let raw = part.get("id").and_then(bits)?;
            let id = packed(part.get("id")?)?;
            let percent = part.get("state").and_then(bits)? & 0xFF;
            (raw & 0xF == 0).then_some((id, percent as f64))
        })
        .collect()
}

/// The duct's modes: each id with the fans a person controls in it.
fn modes(print: &Value) -> Vec<(u64, Vec<u64>)> {
    duct(print)
        .and_then(|duct| duct.get("modeList"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|mode| {
            let id = mode.get("modeId").and_then(Value::as_u64)?;
            let ctrl = mode
                .get("ctrl")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(packed)
                .collect();
            Some((id, ctrl))
        })
        .collect()
}

fn current_mode(print: &Value) -> Option<u64> {
    duct(print)?.get("modeCur")?.as_u64()
}

fn fan(id: u64, percent: f64, settable: bool) -> Option<Fan> {
    let (_, label) = NAMES.iter().find(|(known, _)| *known == id)?;
    Some(Fan {
        label: (*label).to_string(),
        percent,
        id: settable.then(|| id.to_string()),
    })
}

/// The fans to show, with ids for those a person controls in the duct's current mode.
pub(super) fn fans(print: &Value) -> Vec<Fan> {
    let mut parts = parts(print);
    let modes = modes(print);
    let has = |id: u64| parts.iter().any(|(part, _)| *part == id);
    if !modes.is_empty() || (has(1) && has(2)) {
        let current = current_mode(print);
        let controlled: Vec<u64> = if modes.is_empty() {
            LEGACY.to_vec()
        } else {
            modes
                .into_iter()
                .find(|(id, _)| Some(*id) == current)
                .map(|(_, ctrl)| ctrl)
                .unwrap_or_default()
        };
        parts.sort_by_key(|(id, _)| *id);
        return parts
            .into_iter()
            .filter_map(|(id, percent)| fan(id, percent, controlled.contains(&id)))
            .collect();
    }
    let gear = print.get("fan_gear").and_then(bits);
    [
        (1, "cooling_fan_speed"),
        (2, "big_fan1_speed"),
        (3, "big_fan2_speed"),
    ]
    .iter()
    .enumerate()
    .filter_map(|(byte, (id, key))| {
        let percent = match gear {
            Some(gear) => ((gear >> (8 * byte)) & 0xFF) as f64 / 255.0 * 100.0,
            None => {
                let steps = print.get(*key).and_then(number)?;
                if !(0.0..=15.0).contains(&steps) {
                    return None;
                }
                steps / 15.0 * 100.0
            }
        };
        fan(*id, percent.round(), true)
    })
    .collect()
}

/// The air duct, on a printer whose duct offers cooling and heating.
pub(super) fn air_duct(print: &Value) -> Option<AirDuct> {
    let modes: Vec<u8> = modes(print)
        .into_iter()
        .filter_map(|(id, _)| u8::try_from(id).ok())
        .filter(|id| MODES.contains(id))
        .collect();
    let mode = u8::try_from(current_mode(print)?).ok()?;
    (!modes.is_empty()).then_some(AirDuct { mode, modes })
}

/// A fan's speed: `set_fan` with a percentage in tens on a printer with an air duct that speaks
/// Bambu Studio's newer protocol (its report carries `cfg`, `fun`, `aux`, and `stat`, at the root
/// or under `print`), and `M106 P<fan> S<0-255>` otherwise. The fan must be one a person controls
/// in the printer's latest report, whose duct mode may have changed since the saved one.
pub(super) fn set_fan(report: &Value, fan: &str, percent: u8) -> Result<Value, ControlError> {
    let print = report.get("print").unwrap_or(&Value::Null);
    if !fans(print)
        .iter()
        .any(|known| known.id.as_deref() == Some(fan))
    {
        return Err(ControlError::Unsupported);
    }
    let id: u8 = fan.parse().map_err(|_| ControlError::Unsupported)?;
    let newer = duct(print).is_some()
        && ["cfg", "fun", "aux", "stat"]
            .iter()
            .all(|key| report.get(*key).or_else(|| print.get(*key)).is_some());
    if newer {
        let tens = (percent + 5) / 10 * 10;
        return Ok(json!({"print": {
            "sequence_id": "0", "command": "set_fan", "fan_index": id, "speed": tens
        }}));
    }
    let value = (u16::from(percent) * 255 + 50) / 100;
    Ok(json!({"print": {
        "sequence_id": "0", "command": "gcode_line", "param": format!("M106 P{id} S{value}\n")
    }}))
}

/// Switches the air duct's mode, leaving its filter setting as it is, when the printer's latest
/// report still offers that mode.
pub(super) fn set_air_duct(report: &Value, mode: u8) -> Result<Value, ControlError> {
    let print = report.get("print").unwrap_or(&Value::Null);
    if !air_duct(print).is_some_and(|duct| duct.modes.contains(&mode)) {
        return Err(ControlError::Unsupported);
    }
    Ok(
        json!({"print": {"sequence_id": "0", "command": "set_airduct", "modeId": mode, "submode": -1}}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(print: &Value) -> Vec<(String, f64, Option<String>)> {
        fans(print)
            .into_iter()
            .map(|fan| (fan.label, fan.percent, fan.id))
            .collect()
    }

    /// An H2 in cooling mode, where the part and auxiliary fans are a person's and the chamber
    /// fan is the firmware's; a door part (type 1) and the heatbreak fan (0) are not shown.
    fn h2() -> Value {
        json!({"device": {"airduct": {"modeCur": 0, "modeList": [
            {"modeId": 0, "ctrl": [0x10, 0x20], "off": []},
            {"modeId": 1, "ctrl": [0x20], "off": [0x10]},
            {"modeId": 2, "ctrl": [], "off": []}
        ], "parts": [
            {"id": 0x30, "state": 0},
            {"id": 0x10, "state": 0x1_0032},
            {"id": 0x20, "state": 100},
            {"id": 0x01, "state": 1},
            {"id": 0x00, "state": 80}
        ]}}})
    }

    #[test]
    fn the_duct_lists_its_fans_and_the_current_mode_says_which_a_person_controls() {
        let some = |id: &str| Some(id.to_string());
        assert_eq!(
            shown(&h2()),
            [
                ("Part".into(), 50.0, some("1")),
                ("Auxiliary".into(), 100.0, some("2")),
                ("Chamber".into(), 0.0, None),
            ]
        );
        let mut heating = h2();
        heating["device"]["airduct"]["modeCur"] = json!(1);
        let ids: Vec<_> = fans(&heating).into_iter().map(|fan| fan.id).collect();
        assert_eq!(ids, [None, some("2"), None]);
    }

    #[test]
    fn an_h3c_chamber_fan_has_its_own_id() {
        let h3c = json!({"device": {"airduct": {"modeCur": 0, "modeList": [
            {"modeId": 0, "ctrl": [0x20, 0xA0, 0xF0]}
        ], "parts": [{"id": 0x20, "state": 0}, {"id": 0xA0, "state": 30}, {"id": 0xF0, "state": 60}]}}});
        let some = |id: &str| Some(id.to_string());
        assert_eq!(
            shown(&h3c),
            [
                ("Auxiliary".into(), 0.0, some("2")),
                ("Auxiliary 2".into(), 30.0, some("10")),
                ("Chamber".into(), 60.0, some("15")),
            ]
        );
    }

    #[test]
    fn older_printers_give_steps_or_a_byte_per_fan_and_every_fan_is_set() {
        let steps = json!({"cooling_fan_speed": "15", "big_fan1_speed": "6", "big_fan2_speed": 0,
            "device": {"airduct": {"parts": [{"id": 0x10, "state": 5}]}}});
        let some = |id: &str| Some(id.to_string());
        assert_eq!(
            shown(&steps),
            [
                ("Part".into(), 100.0, some("1")),
                ("Auxiliary".into(), 40.0, some("2")),
                ("Chamber".into(), 0.0, some("3")),
            ]
        );
        let gear = json!({"fan_gear": 0x00_80FF, "cooling_fan_speed": "0"});
        let percents: Vec<_> = fans(&gear).into_iter().map(|fan| fan.percent).collect();
        assert_eq!(percents, [100.0, 50.0, 0.0]);
    }

    #[test]
    fn the_air_duct_offers_cooling_and_heating_only() {
        assert_eq!(
            air_duct(&h2()),
            Some(AirDuct {
                mode: 0,
                modes: vec![0, 1]
            })
        );
        assert_eq!(air_duct(&json!({"cooling_fan_speed": "15"})), None);
    }

    #[test]
    fn a_fan_is_set_with_set_fan_where_the_printer_speaks_it_and_m106_otherwise() {
        let mut print = h2();
        for key in ["cfg", "aux", "stat"] {
            print[key] = json!("0");
        }
        // `fun` may come at the root rather than under `print`.
        let newer = json!({"fun": "0", "print": print});
        assert_eq!(
            set_fan(&newer, "2", 75).unwrap()["print"],
            json!({"sequence_id": "0", "command": "set_fan", "fan_index": 2, "speed": 80})
        );
        let without_fun = json!({"print": newer["print"].clone()});
        assert_eq!(
            set_fan(&without_fun, "2", 100).unwrap()["print"]["param"],
            "M106 P2 S255\n"
        );
        let older = json!({"print": {"cooling_fan_speed": "0", "big_fan2_speed": "15"}});
        assert_eq!(
            set_fan(&older, "1", 50).unwrap()["print"]["param"],
            "M106 P1 S128\n"
        );
        assert_eq!(
            set_fan(&older, "3", 100).unwrap()["print"]["param"],
            "M106 P3 S255\n"
        );
        assert_eq!(set_fan(&older, "fan", 50), Err(ControlError::Unsupported));
    }

    #[test]
    fn a_fan_or_duct_mode_the_latest_report_no_longer_offers_is_not_sent() {
        // The part fan (1) is a person's in cooling mode but the firmware's in heating mode.
        let mut heating = h2();
        heating["device"]["airduct"]["modeCur"] = json!(1);
        let report = json!({"print": heating});
        assert_eq!(set_fan(&report, "1", 50), Err(ControlError::Unsupported));
        assert!(set_fan(&report, "2", 50).is_ok());
        // A printer that has not reported the auxiliary fan.
        let older = json!({"print": {"cooling_fan_speed": "0"}});
        assert_eq!(set_fan(&older, "2", 50), Err(ControlError::Unsupported));
        assert_eq!(set_air_duct(&report, 2), Err(ControlError::Unsupported));
        assert_eq!(set_air_duct(&older, 0), Err(ControlError::Unsupported));
    }

    #[test]
    fn the_air_duct_is_switched_with_set_airduct() {
        assert_eq!(
            set_air_duct(&json!({"print": h2()}), 1).unwrap()["print"],
            json!({"sequence_id": "0", "command": "set_airduct", "modeId": 1, "submode": -1})
        );
    }
}
