//! A Bambu printer pushes `device/{serial}/report` messages. A full report answers `pushall`;
//! after that most messages carry only what changed, so they are merged into the last one.

use serde_json::Value;

use super::ams;
use super::device;
use super::drying;
use super::errors;
use super::heaters;
use super::motion;
use super::positions;
use super::stage;
use crate::printers::protocol::DeveloperMode;
use crate::printers::status::Details;
use crate::printers::status::PrinterStatus;
use crate::printers::status::Readings;

/// Merges `update` into `report`. Objects merge key by key, and so do the AMS units in `ams` by
/// their `id` and an AMS 3H's zones in `zone_info` by their `zone_id`, since an update can carry
/// only what changed in one of them. Anything else replaces.
pub fn merge(report: &mut Value, update: Value) {
    match (report, update) {
        (Value::Object(into), Value::Object(from)) => {
            for (key, value) in from {
                let slot = into.entry(key.clone()).or_insert(Value::Null);
                match key.as_str() {
                    // The update lists the units there are now.
                    "ams" => merge_by(slot, value, "id", false),
                    // A unit's zones stay the same; an update can name only one.
                    "zone_info" => merge_by(slot, value, "zone_id", true),
                    _ => merge(slot, value),
                }
            }
        }
        (slot, value) => *slot = value,
    }
}

/// Merges a list whose items each carry `key` item by item, keeping the items the update leaves
/// out when `keep` says to. Anything else merges as `merge` does.
fn merge_by(report: &mut Value, update: Value, key: &str, keep: bool) {
    let keyed = report.is_array()
        && update
            .as_array()
            .is_some_and(|items| items.iter().all(|item| item.get(key).is_some()));
    match (report, update) {
        (Value::Array(before), Value::Array(items)) if keyed => {
            let mut merged: Vec<Value> = items
                .into_iter()
                .map(|item| {
                    let same = before.iter().position(|old| old.get(key) == item.get(key));
                    let mut into = same.map_or(Value::Null, |index| before.remove(index));
                    merge(&mut into, item);
                    into
                })
                .collect();
            if keep {
                merged.append(before);
            }
            *before = merged;
        }
        (report, update) => merge(report, update),
    }
}

/// A full report is the answer to `pushall`: it carries `fun`, or, from printers that never send
/// `fun`, the whole `print` object of thirty-odd fields. Updates carry only a few changed fields.
pub fn is_full(update: &Value) -> bool {
    let Some(print) = update.get("print").and_then(Value::as_object) else {
        return false;
    };
    let usable = print
        .get("gcode_state")
        .and_then(Value::as_str)
        .is_some_and(|state| !state.trim().is_empty());
    usable && (has_fun(update) || print.len() > FULL_REPORT_FIELDS)
}

/// More `print` fields than any partial update carries.
const FULL_REPORT_FIELDS: usize = 30;

pub fn has_fun(report: &Value) -> bool {
    report.get("fun").is_some() || report.pointer("/print/fun").is_some()
}

pub fn forget_fun(report: &mut Value) {
    if let Some(root) = report.as_object_mut() {
        root.remove("fun");
    }
    if let Some(print) = report.get_mut("print").and_then(Value::as_object_mut) {
        print.remove("fun");
    }
}

/// Bit 29 of `fun` is clear when Developer Mode is on. Older/model-specific fields such as
/// `flag3` have no verified mapping across supported models and firmware, so are not used.
pub fn developer_mode(report: &Value) -> DeveloperMode {
    let root = report.get("fun").map(feature_bits);
    let print = report.pointer("/print/fun").map(feature_bits);
    let bits = match (root, print) {
        (Some(root), Some(print)) if root == print => root,
        (Some(bits), None) | (None, Some(bits)) => bits,
        _ => None,
    };
    match bits {
        Some(bits) if bits & 0x2000_0000 == 0 => DeveloperMode::On,
        Some(_) => DeveloperMode::Off,
        None => DeveloperMode::Unverified,
    }
}

/// The printer's feature bits, `fun`, sent as hexadecimal or as a number.
pub fn fun(report: &Value) -> Option<u64> {
    feature_bits(report.get("fun").or_else(|| report.pointer("/print/fun"))?)
}

fn feature_bits(value: &Value) -> Option<u64> {
    match value {
        Value::String(hex) => u64::from_str_radix(hex.trim_start_matches("0x"), 16).ok(),
        value => value.as_u64(),
    }
}

/// Whether the printer speaks Bambu Studio's newer protocol: its report carries `cfg`, `fun`,
/// `aux`, and `stat`, at the root or under `print`.
pub fn newer_protocol(report: &Value) -> bool {
    let print = report.get("print").unwrap_or(&Value::Null);
    ["cfg", "fun", "aux", "stat"]
        .iter()
        .all(|key| report.get(*key).or_else(|| print.get(*key)).is_some())
}

/// Bambu's print states, in the job-state words the rest of Prism3D uses. A job a person
/// cancelled ends as `FAILED` on the printer, and as `cancelled` here.
fn job_state(state: &str, print: &Value) -> &'static str {
    match state {
        "RUNNING" | "PREPARE" | "SLICING" => "printing",
        "PAUSE" => "paused",
        "FINISH" => "complete",
        "FAILED" if stage::cancelled(print) => "cancelled",
        "FAILED" => "error",
        _ => "standby",
    }
}

/// Unknown states may display as standby, but cannot authorize a command.
pub(super) fn confirmed_idle(report: &Value) -> bool {
    matches!(
        report.pointer("/print/gcode_state").and_then(Value::as_str),
        Some("IDLE" | "FINISH" | "FAILED")
    )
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
    let heaters = heaters::heaters(print);
    let (units, slots) = ams::filament(print);
    PrinterStatus {
        state: "connected".to_string(),
        errors: errors::errors(print),
        job_state: text("gcode_state").map(|state| job_state(state, print).to_string()),
        job_name: text("subtask_name")
            .or_else(|| text("gcode_file"))
            .map(str::to_string),
        job_id: job_id(print),
        job_progress: number("mc_percent").map(|percent| percent / 100.0),
        print_duration: None,
        filament_flowed: false,
        remaining_seconds: number("mc_remaining_time").map(|minutes| minutes * 60.0),
        readings: Some(Readings {
            hardware: None,
            snapmaker_hardware: None,
            nozzle: heaters.nozzle,
            bed: heaters.bed,
            chamber: heaters.chamber,
            bed_target: heaters.bed_target,
            chamber_target: heaters.chamber_target,
            toolheads: heaters.toolheads,
            slots,
            positions: Some(positions::positions(print)),
            feeds: Vec::new(),
            drying: drying::drying(print),
            light: light(print),
            details: Details {
                units,
                motion: Some(motion::motion(report, heaters.extruding)),
                ..device::details(print)
            },
        }),
    }
}

/// The printer's id for this print: the subtask, else the task. A print sent over the LAN may
/// report neither, as `"0"`, and is then told apart by name.
fn job_id(print: &Value) -> Option<String> {
    ["subtask_id", "task_id"]
        .iter()
        .filter_map(|key| match print.get(*key)? {
            Value::String(id) => Some(id.clone()),
            Value::Number(id) => Some(id.to_string()),
            _ => None,
        })
        .find(|id| !id.is_empty() && id != "0")
}

fn light(print: &Value) -> Option<bool> {
    let lights = print.get("lights_report")?.as_array()?;
    let chamber = lights
        .iter()
        .find(|light| light.get("node").and_then(Value::as_str) == Some("chamber_light"))?;
    Some(chamber.get("mode").and_then(Value::as_str) == Some("on"))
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
    fn ams_units_merge_by_id_and_an_ams_3hs_zones_by_zone_id() {
        let mut report = json!({"print": {"ams": {"ams": [
            {"id": "0", "humidity_raw": "30", "tray": [{"id": "0"}]},
            {"id": "32", "zone_info": [
                {"zone_id": 0, "zone_slots": [5, 7], "info": "20"},
                {"zone_id": 1, "zone_slots": [0, 1, 2, 3, 4, 6, 8], "info": "0"}
            ]}
        ]}}});
        merge(
            &mut report,
            json!({"print": {"ams": {"ams": [{"id": "32", "zone_info": [{"zone_id": 0, "info": "21"}]}]}}}),
        );
        assert_eq!(
            report,
            json!({"print": {"ams": {"ams": [{"id": "32", "zone_info": [
                {"zone_id": 0, "zone_slots": [5, 7], "info": "21"},
                {"zone_id": 1, "zone_slots": [0, 1, 2, 3, 4, 6, 8], "info": "0"}
            ]}]}}}),
            "a unit the update leaves out is gone, and a zone it leaves out stays"
        );
        merge(
            &mut report,
            json!({"print": {"ams": {"ams": [{"tray": []}]}}}),
        );
        assert_eq!(
            report["print"]["ams"]["ams"],
            json!([{"tray": []}]),
            "no ids: replaced"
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
    fn the_job_id_is_the_subtask_else_the_task_and_a_lan_print_has_none() {
        let id = |print: Value| parse(&json!({ "print": print })).job_id;
        assert_eq!(
            id(json!({"subtask_id": "2201", "task_id": "1100"})).as_deref(),
            Some("2201")
        );
        assert_eq!(
            id(json!({"subtask_id": "0", "task_id": 1100})).as_deref(),
            Some("1100")
        );
        assert_eq!(id(json!({"subtask_id": "0", "task_id": "0"})), None);
        assert_eq!(
            id(json!({"subtask_id": null, "task_id": "1100"})).as_deref(),
            Some("1100")
        );
        assert_eq!(id(json!({})), None);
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
            assert_eq!(job_state(bambu, &serde_json::Value::Null), ours, "{bambu}");
        }
    }

    #[test]
    fn developer_mode_is_read_from_bit_29_of_fun() {
        for (report, expected) in [
            (json!({"fun": "41C18FFF"}), DeveloperMode::On),
            (json!({"fun": "61C18FFF"}), DeveloperMode::Off),
            (
                json!({"print": {"fun": 0x2000_0000_u64}}),
                DeveloperMode::Off,
            ),
            (json!({"fun": "broken"}), DeveloperMode::Unverified),
            (
                json!({"fun": [], "print": {"fun": 0}}),
                DeveloperMode::Unverified,
            ),
            (
                json!({"fun": "41C18FFF", "print": {"fun": "61C18FFF"}}),
                DeveloperMode::Unverified,
            ),
            (json!({"print": {"flag3": 0}}), DeveloperMode::Unverified),
        ] {
            assert_eq!(developer_mode(&report), expected);
        }
    }

    #[test]
    fn only_a_report_with_fun_or_the_whole_print_object_is_full() {
        assert!(is_full(
            &json!({"print": {"fun": "41C18FFF", "gcode_state": "IDLE"}})
        ));
        assert!(is_full(
            &json!({"fun": "41C18FFF", "print": {"gcode_state": "IDLE"}})
        ));
        assert!(!is_full(&json!({"fun": "41C18FFF", "print": {}})));
        let mut whole: serde_json::Map<String, Value> =
            (0..40).map(|n| (format!("field_{n}"), json!(n))).collect();
        assert!(!is_full(&json!({ "print": whole })));
        whole.insert("gcode_state".into(), json!("IDLE"));
        assert!(is_full(&json!({ "print": whole })));
        assert!(!is_full(
            &json!({"print": {"gcode_state": "RUNNING", "mc_percent": 42}})
        ));
        assert!(!is_full(&json!({"info": {}})));
    }
}
