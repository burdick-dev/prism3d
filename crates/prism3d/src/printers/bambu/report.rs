//! A Bambu printer pushes `device/{serial}/report` messages. A full report answers `pushall`;
//! after that most messages carry only what changed, so they are merged into the last one.

use serde_json::Value;

use crate::printers::status::PrinterStatus;
use crate::printers::status::Readings;
use crate::printers::status::Slot;
use crate::printers::status::Toolhead;

/// Merges `update` into `report`. Objects merge key by key; anything else replaces.
pub fn merge(report: &mut Value, update: Value) {
    match (report, update) {
        (Value::Object(into), Value::Object(from)) => {
            for (key, value) in from {
                merge(into.entry(key).or_insert(Value::Null), value);
            }
        }
        (slot, value) => *slot = value,
    }
}

/// A full report is the answer to `pushall`: it carries `fun`, or, from printers that never send
/// `fun`, the whole `print` object of thirty-odd fields. Updates carry only a few changed fields.
pub fn is_full(update: &Value) -> bool {
    let print = update.get("print");
    update.get("fun").is_some()
        || print.is_some_and(|print| print.get("fun").is_some())
        || print
            .and_then(Value::as_object)
            .is_some_and(|print| print.len() > FULL_REPORT_FIELDS)
}

/// More `print` fields than any partial update carries.
const FULL_REPORT_FIELDS: usize = 30;

/// Bit 29 of `fun` is clear when Developer Mode is on. Some printers, such as the A1 and P1
/// series, send no `fun` in a full report; their mode cannot be read, so it is not held against
/// them.
pub fn developer_mode(report: &Value) -> bool {
    let fun = report.get("fun").or_else(|| report.pointer("/print/fun"));
    let bits = match fun {
        Some(Value::String(hex)) => u64::from_str_radix(hex.trim_start_matches("0x"), 16).ok(),
        Some(value) => value.as_u64(),
        None => return true,
    };
    bits.is_none_or(|bits| bits & 0x2000_0000 == 0)
}

/// Bambu's print states, in the job-state words the rest of Prism3D uses.
fn job_state(state: &str) -> &'static str {
    match state {
        "RUNNING" | "PREPARE" | "SLICING" => "printing",
        "PAUSE" => "paused",
        "FINISH" => "complete",
        "FAILED" => "error",
        _ => "standby",
    }
}

pub fn parse(report: &Value) -> PrinterStatus {
    let print = report.get("print").unwrap_or(&Value::Null);
    let number = |key: &str| print.get(key).and_then(Value::as_f64);
    let text = |key: &str| {
        print
            .get(key)
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
    };
    let nozzle = number("nozzle_temper");
    PrinterStatus {
        state: "connected".to_string(),
        job_state: text("gcode_state").map(|state| job_state(state).to_string()),
        job_name: text("subtask_name")
            .or_else(|| text("gcode_file"))
            .map(str::to_string),
        job_progress: number("mc_percent").map(|percent| percent / 100.0),
        print_duration: None,
        remaining_seconds: number("mc_remaining_time").map(|minutes| minutes * 60.0),
        readings: Some(Readings {
            nozzle,
            bed: number("bed_temper"),
            chamber: number("chamber_temper"),
            toolheads: vec![Toolhead {
                label: "T1".to_string(),
                temperature: nozzle,
                target: number("nozzle_target_temper"),
                active: false,
            }],
            slots: slots(print),
            light: light(print),
        }),
    }
}

fn light(print: &Value) -> Option<bool> {
    let lights = print.get("lights_report")?.as_array()?;
    let chamber = lights
        .iter()
        .find(|light| light.get("node").and_then(Value::as_str) == Some("chamber_light"))?;
    Some(chamber.get("mode").and_then(Value::as_str) == Some("on"))
}

/// Every AMS tray in order, numbered from 1. `None` when the printer reports no AMS.
fn slots(print: &Value) -> Option<Vec<Slot>> {
    let units = print.pointer("/ams/ams")?.as_array()?;
    let trays = units
        .iter()
        .filter_map(|unit| unit.get("tray").and_then(Value::as_array))
        .flatten();
    Some(
        trays
            .enumerate()
            .map(|(index, tray)| {
                let material = tray
                    .get("tray_type")
                    .and_then(Value::as_str)
                    .filter(|kind| !kind.is_empty());
                let color = tray
                    .get("tray_color")
                    .and_then(Value::as_str)
                    .filter(|rgba| material.is_some() && rgba.len() >= 6)
                    .map(|rgba| format!("#{}", &rgba[..6]));
                Slot {
                    index: index + 1,
                    loaded: material.is_some(),
                    material: material.map(str::to_string),
                    color,
                }
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn partial_reports_merge_into_the_full_one() {
        let mut report =
            json!({"print": {"gcode_state": "RUNNING", "mc_percent": 10, "nozzle_temper": 220.0}});
        merge(&mut report, json!({"print": {"mc_percent": 42}}));
        assert_eq!(
            report,
            json!({"print": {"gcode_state": "RUNNING", "mc_percent": 42, "nozzle_temper": 220.0}})
        );
    }

    #[test]
    fn a_printing_x1c_reports_its_job_temperatures_trays_and_light() {
        let report = json!({"print": {
            "gcode_state": "RUNNING", "subtask_name": "Benchy", "mc_percent": 42, "mc_remaining_time": 37,
            "nozzle_temper": 219.5, "nozzle_target_temper": 220.0, "bed_temper": 55.0, "chamber_temper": 31.0,
            "lights_report": [{"node": "chamber_light", "mode": "on"}],
            "ams": {"ams": [{"id": "0", "tray": [
                {"id": "0", "tray_type": "PLA", "tray_color": "FF8800FF"},
                {"id": "1", "tray_type": "", "tray_color": "00000000"}
            ]}]}
        }});
        let status = parse(&report);
        assert_eq!(status.job_state.as_deref(), Some("printing"));
        assert_eq!(status.job_name.as_deref(), Some("Benchy"));
        assert_eq!(status.job_progress, Some(0.42));
        assert_eq!(status.remaining_seconds, Some(2220.0));
        let readings = status.readings.unwrap();
        assert_eq!(
            (readings.nozzle, readings.bed, readings.chamber),
            (Some(219.5), Some(55.0), Some(31.0))
        );
        assert_eq!(readings.light, Some(true));
        let slots = readings.slots.unwrap();
        assert_eq!(slots[0].material.as_deref(), Some("PLA"));
        assert_eq!(slots[0].color.as_deref(), Some("#FF8800"));
        assert!(!slots[1].loaded);
        assert_eq!(slots[1].color, None);
    }

    #[test]
    fn states_map_to_job_states() {
        for (bambu, ours) in [
            ("IDLE", "standby"),
            ("PREPARE", "printing"),
            ("RUNNING", "printing"),
            ("PAUSE", "paused"),
            ("FINISH", "complete"),
            ("FAILED", "error"),
        ] {
            assert_eq!(job_state(bambu), ours, "{bambu}");
        }
    }

    #[test]
    fn developer_mode_is_read_from_bit_29_of_fun() {
        assert!(developer_mode(&json!({"fun": "41C18FFF"})));
        assert!(!developer_mode(&json!({"fun": "61C18FFF"})));
        assert!(!developer_mode(&json!({"print": {"fun": 0x2000_0000_u64}})));
        assert!(developer_mode(&json!({"print": {}})));
    }

    #[test]
    fn only_a_report_with_fun_or_the_whole_print_object_is_full() {
        assert!(is_full(&json!({"print": {"fun": "41C18FFF"}})));
        assert!(is_full(&json!({"fun": "41C18FFF", "print": {}})));
        let whole: serde_json::Map<String, Value> =
            (0..40).map(|n| (format!("field_{n}"), json!(n))).collect();
        assert!(is_full(&json!({ "print": whole })));
        assert!(!is_full(
            &json!({"print": {"gcode_state": "RUNNING", "mc_percent": 42}})
        ));
        assert!(!is_full(&json!({"info": {}})));
    }
}
