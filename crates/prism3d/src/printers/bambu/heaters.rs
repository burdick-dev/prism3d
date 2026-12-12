//! A Bambu printer's heaters: the nozzles, bed, and chamber. The H2 and H3 printers report them
//! under `device`, packed; older printers at the top of `print`.

use serde_json::Value;

use super::device::bits;
use super::device::number;
use super::nozzle;
use crate::printers::status::Toolhead;

const BED_TEMP: &str = "/bed/info/temp";
const CHAMBER_TEMP: &str = "/ctc/info/temp";

/// Newer printers pack a heater's target and temperature into one number while it heats:
/// the target times 65536 plus the temperature. At 500 or below it is the temperature alone, and
/// the heater is off.
fn packed(value: &Value) -> Option<(f64, Option<f64>)> {
    let value = number(value)?;
    if !(0.0..=f64::from(u32::MAX)).contains(&value) {
        return None;
    }
    if value <= 500.0 {
        return Some((value, None));
    }
    // Only convert whole packed values. The range check also rejected NaN and infinities.
    if value.fract() != 0.0 {
        return None;
    }
    let raw = value as u32;
    Some((f64::from(raw & 0xFFFF), Some(f64::from(raw >> 16))))
}

/// Validate the source and completeness of the heater data before using dashboard readings
/// to authorize power-off. The dashboard may fall back to legacy fields or show part of a list.
pub(super) fn complete_for_power_off(print: &Value, serial: &str) -> bool {
    let prefix = serial.get(..3);
    // The serial names the MQTT topic the printer actually answered on. The model selected
    // in Prism3D is only a display choice. Known X1, P1 and A1 serials use legacy readings
    // when there is no modern extruder block; unknown serials must supply modern evidence.
    // Prefixes: https://wiki.bambulab.com/en/general/find-sn
    let legacy = matches!(
        prefix,
        Some("00M" | "00W" | "001" | "03W" | "01P" | "01C" | "01S" | "039" | "01N" | "030" | "03N")
    );
    let device = print.get("device").unwrap_or(&Value::Null);
    if [BED_TEMP, CHAMBER_TEMP].into_iter().any(|path| {
        device
            .pointer(path)
            .is_some_and(|value| packed(value).is_none())
    }) {
        return false;
    }
    let Some(extruder) = device.get("extruder") else {
        return legacy;
    };
    // The H2D, H2D Pro and H2C have two heated extruders even if a report only lists one.
    let known_count = match prefix {
        Some("094" | "239" | "31B") => Some(2),
        _ if legacy => Some(1),
        _ => None,
    };
    complete_extruders(extruder, known_count)
}

fn complete_extruders(extruder: &Value, known_count: Option<u64>) -> bool {
    let Some(list) = extruder.get("info").and_then(Value::as_array) else {
        return false;
    };
    // Bambu Studio's V2 parser reads the extruder count in the low four bits of `state`.
    let count = extruder.get("state").map_or(known_count, |state| {
        let raw = u32::try_from(bits(state)?).ok()?;
        Some(u64::from(raw & 0xF))
    });
    if known_count.is_some_and(|known| count != Some(known)) {
        return false;
    }
    let id = |entry: &Value| {
        entry
            .get("id")
            .filter(|value| value.is_u64() || value.is_string())
            .and_then(bits)
    };
    let complete = match (count, list.as_slice()) {
        (Some(1), [main]) => id(main) == Some(0),
        (Some(2), [first, second]) => {
            matches!(
                (id(first), id(second)),
                (Some(0), Some(1)) | (Some(1), Some(0))
            )
        }
        _ => false,
    };
    complete
        && list
            .iter()
            .all(|entry| entry.get("temp").and_then(packed).is_some())
}

pub(super) struct Heaters {
    pub nozzle: Option<f64>,
    /// The temperature of the extruder an E move drives: the only one, or the active one of two.
    /// Unknown when a printer with two does not say which is active.
    pub extruding: Option<f64>,
    pub bed: Option<f64>,
    pub chamber: Option<f64>,
    pub bed_target: Option<f64>,
    pub chamber_target: Option<f64>,
    pub toolheads: Vec<Toolhead>,
}

/// The nozzle, bed, and chamber. Newer printers report them under `device`; older ones at the
/// top of `print`, where the H2 and H3 values cannot be trusted.
pub(super) fn heaters(print: &Value) -> Heaters {
    let device = print.get("device").unwrap_or(&Value::Null);
    let reading = |path: &str, temp: &str, target: &str| {
        if let Some(value) = device.pointer(path) {
            packed(value).map_or((None, None), |(temp, target)| (Some(temp), target))
        } else {
            (
                print.get(temp).and_then(number),
                print.get(target).and_then(number),
            )
        }
    };
    let toolheads = extruders(device).unwrap_or_else(|| {
        let temperature = print.get("nozzle_temper").and_then(number);
        vec![Toolhead {
            label: "T1".to_string(),
            temperature,
            target: print.get("nozzle_target_temper").and_then(number),
            active: false,
            nozzle: nozzle::top_level(print),
        }]
    });
    let nozzle = toolheads
        .iter()
        .find(|toolhead| toolhead.active)
        .or(toolheads.first())
        .and_then(|toolhead| toolhead.temperature);
    let extruding = match toolheads.as_slice() {
        [only] => only.temperature,
        pair => pair
            .iter()
            .find(|toolhead| toolhead.active)
            .and_then(|toolhead| toolhead.temperature),
    };
    let (bed, bed_target) = reading(BED_TEMP, "bed_temper", "bed_target_temper");
    let (chamber, chamber_target) =
        reading(CHAMBER_TEMP, "chamber_temper", "chamber_target_temper");
    Heaters {
        nozzle,
        extruding,
        bed,
        chamber,
        bed_target,
        chamber_target,
        toolheads,
    }
}

/// `device.extruder.info`: one entry per extruder. With two, id 0 is the right one and id 1 the
/// left, and bits 4 to 7 of `device.extruder.state` say which is printing.
fn extruders(device: &Value) -> Option<Vec<Toolhead>> {
    let list = device.pointer("/extruder/info")?.as_array()?;
    if list.is_empty() {
        return None;
    }
    let pair = list.len() > 1;
    let active = nozzle::current_extruder(device);
    let mut toolheads: Vec<(u64, Toolhead)> = list
        .iter()
        .filter_map(|entry| {
            let id = entry.get("id").and_then(bits).unwrap_or(0);
            let (temperature, target) = packed(entry.get("temp")?)?;
            let label = match (pair, id) {
                (false, _) => "T1",
                (true, 0) => "Right",
                (true, _) => "Left",
            };
            Some((
                id,
                Toolhead {
                    label: label.to_string(),
                    temperature: Some(temperature),
                    target,
                    active: pair && active == Some(id),
                    nozzle: nozzle::on_extruder(device, id),
                },
            ))
        })
        .collect();
    // Left before right, as a person faces the printer.
    toolheads.sort_by_key(|(id, _)| std::cmp::Reverse(*id));
    Some(
        toolheads
            .into_iter()
            .map(|(_, toolhead)| toolhead)
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn packed_readings_give_the_temperature_and_the_target() {
        assert_eq!(packed(&json!(22.0)), Some((22.0, None)));
        assert_eq!(
            packed(&json!(220 * 65536 + 218)),
            Some((218.0, Some(220.0)))
        );
    }

    #[test]
    fn invalid_packed_temperatures_are_not_readings() {
        for temp in [
            json!("NaN"),
            json!("inf"),
            json!("-inf"),
            json!(-1),
            json!(4_294_967_296_u64),
            json!(65_536.5),
        ] {
            let print = json!({"device": {
                "extruder": {"info": [{"id": 0, "temp": temp}]},
                "bed": {"info": {"temp": temp}},
                "ctc": {"info": {"temp": temp}}
            }});
            let read = heaters(&print);
            assert_eq!(
                (read.nozzle, read.bed, read.chamber),
                (None, None, None),
                "{temp}"
            );
        }
    }

    #[test]
    fn an_h2d_reports_both_extruders_and_which_is_printing() {
        let print = json!({
            "nozzle_temper": 999.0,
            "device": {
                "extruder": {"state": 0x0012, "info": [
                    {"id": 0, "temp": 25},
                    {"id": 1, "temp": 220 * 65536 + 218}
                ]},
                "bed": {"info": {"temp": 60 * 65536 + 58}},
                "ctc": {"info": {"temp": 31}}
            }
        });
        let heaters = heaters(&print);
        let labels: Vec<_> = heaters
            .toolheads
            .iter()
            .map(|t| (t.label.as_str(), t.active))
            .collect();
        assert_eq!(labels, [("Left", true), ("Right", false)]);
        assert_eq!(heaters.toolheads[0].target, Some(220.0));
        assert_eq!(
            (heaters.nozzle, heaters.bed, heaters.chamber),
            (Some(218.0), Some(58.0), Some(31.0))
        );
        assert_eq!(heaters.extruding, Some(218.0));
    }

    #[test]
    fn with_two_extruders_and_none_active_no_temperature_is_trusted_for_extruding() {
        let print = json!({"device": {"extruder": {"info": [
            {"id": 0, "temp": 25},
            {"id": 1, "temp": 200}
        ]}}});
        let heaters = heaters(&print);
        assert_eq!(heaters.nozzle, Some(200.0));
        assert_eq!(heaters.extruding, None);
    }

    #[test]
    fn an_x1c_reports_its_one_nozzle_from_the_top_of_the_report() {
        let print = json!({"nozzle_temper": 219.5, "nozzle_target_temper": 220.0, "bed_temper": 55.0, "chamber_temper": 31.0});
        let heaters = heaters(&print);
        assert_eq!(heaters.toolheads.len(), 1);
        assert_eq!(heaters.toolheads[0].target, Some(220.0));
        assert_eq!(
            (heaters.nozzle, heaters.bed, heaters.chamber),
            (Some(219.5), Some(55.0), Some(31.0))
        );
    }

    #[test]
    fn an_h3c_reads_its_one_extruder_from_device_and_not_the_stale_top_level_nozzle() {
        let print = json!({
            "nozzle_temper": 140.0,
            "device": {"extruder": {"info": [{"id": 0, "temp": 220 * 65536 + 219}]}}
        });
        let read = heaters(&print);
        assert_eq!(read.toolheads.len(), 1);
        let only = &read.toolheads[0];
        assert_eq!(
            (only.label.as_str(), only.target, only.active),
            ("T1", Some(220.0), false)
        );
        assert_eq!(read.nozzle, Some(219.0));
        let empty = json!({"nozzle_temper": 30.0, "device": {"extruder": {"info": []}}});
        assert_eq!(heaters(&empty).nozzle, Some(30.0));
    }

    #[test]
    fn each_heater_carries_the_nozzle_on_it() {
        let print = json!({"device": {
            "extruder": {"state": 0x0012, "info": [{"id": 0, "temp": 25}, {"id": 1, "temp": 28}]},
            "nozzle": {"info": [{"id": 0, "type": "HS05", "diameter": 0.4}, {"id": 1, "type": "HS01", "diameter": 0.4, "tm": 350}]}
        }});
        let read = heaters(&print);
        let left = read.toolheads[0].nozzle.as_ref().unwrap();
        let right = read.toolheads[1].nozzle.as_ref().unwrap();
        assert_eq!(
            (left.material.as_deref(), left.max_temp),
            (Some("Hardened steel"), Some(350.0))
        );
        assert_eq!(right.material.as_deref(), Some("Tungsten carbide"));
        let x1c = heaters(
            &json!({"nozzle_temper": 220.0, "nozzle_type": "hardened_steel", "nozzle_diameter": 0.4}),
        );
        assert_eq!(
            x1c.toolheads[0].nozzle.as_ref().unwrap().diameter,
            Some(0.4)
        );
    }
}
