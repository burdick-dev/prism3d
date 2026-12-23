//! What a Bambu printer is doing before its first layer, and whether a failed job was cancelled.
//! The stage codes are the ones `stg_cur` reports, as the community has documented them; Bambu
//! does not publish them.

use serde_json::Value;

use super::device::bits;

/// The `print_error` a Bambu printer reports when a person cancels the job: the job then ends as
/// `FAILED`, but nothing went wrong.
const CANCELLED: u64 = 0x0300_400C;

/// Whether a `FAILED` job was cancelled by a person rather than ended by an error.
pub(super) fn cancelled(print: &Value) -> bool {
    print.get("print_error").and_then(bits) == Some(CANCELLED)
}

/// The preparation step the printer is on, such as "Auto bed levelling", while the job has not
/// reached its first layer. `None` once it is printing, or for a step that is not preparation.
pub(super) fn preparing(print: &Value) -> Option<&'static str> {
    let state = print.get("gcode_state").and_then(Value::as_str)?;
    let layer = print.get("layer_num").and_then(Value::as_u64).unwrap_or(0);
    let before_first_layer =
        matches!(state, "PREPARE" | "SLICING") || (state == "RUNNING" && layer == 0);
    if !before_first_layer {
        return None;
    }
    step(print.get("stg_cur").and_then(Value::as_i64)?)
}

/// Where the preparation step is among the steps the printer planned for this job, which it lists
/// in `stg`, and how many there are: `(2, 4)` for the second of four. Only while `preparing`
/// names the step.
pub(super) fn preparing_step(print: &Value) -> Option<(u32, u32)> {
    preparing(print)?;
    let current = print.get("stg_cur").and_then(Value::as_i64)?;
    let planned = print.get("stg").and_then(Value::as_array)?;
    let at = planned
        .iter()
        .position(|code| code.as_i64() == Some(current))?;
    Some((
        u32::try_from(at + 1).ok()?,
        u32::try_from(planned.len()).ok()?,
    ))
}

fn step(code: i64) -> Option<&'static str> {
    Some(match code {
        1 => "Auto bed levelling",
        2 => "Heating the bed",
        3 => "Sweeping XY mech mode",
        7 => "Heating the nozzle",
        8 | 19 => "Calibrating extrusion",
        9 => "Scanning the bed surface",
        10 => "Inspecting the first layer",
        11 => "Identifying the build plate",
        12 | 18 => "Calibrating the micro lidar",
        13 => "Homing the toolhead",
        14 => "Cleaning the nozzle tip",
        15 => "Checking the extruder temperature",
        22 => "Unloading filament",
        24 => "Loading filament",
        25 => "Calibrating motor noise",
        29 => "Cooling the chamber",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::printers::bambu::device::details;

    #[test]
    fn a_job_a_person_cancelled_is_told_apart_from_one_that_failed() {
        assert!(cancelled(
            &json!({"gcode_state": "FAILED", "print_error": 50_348_044})
        ));
        assert!(!cancelled(
            &json!({"gcode_state": "FAILED", "print_error": 50_364_418})
        ));
        assert!(!cancelled(&json!({"gcode_state": "FAILED"})));
    }

    #[test]
    fn preparation_progress_follows_the_planned_codes_even_when_labels_repeat() {
        let steps = [
            (13, "Homing the toolhead"),
            (2, "Heating the bed"),
            (11, "Identifying the build plate"),
            (22, "Unloading filament"),
            (24, "Loading filament"),
            (15, "Checking the extruder temperature"),
            (14, "Cleaning the nozzle tip"),
            (3, "Sweeping XY mech mode"),
            (25, "Calibrating motor noise"),
            (12, "Calibrating the micro lidar"),
            (9, "Scanning the bed surface"),
            (8, "Calibrating extrusion"),
            (18, "Calibrating the micro lidar"),
            (19, "Calibrating extrusion"),
            (29, "Cooling the chamber"),
            (10, "Inspecting the first layer"),
        ];
        let mut print = json!({
            "gcode_state": "RUNNING", "layer_num": 0, "stg": steps.map(|(code, _)| code)
        });
        for (index, (code, label)) in steps.into_iter().enumerate() {
            print["stg_cur"] = json!(code);
            let read = details(&print);
            assert_eq!(read.preparing.as_deref(), Some(label), "stage {code}");
            assert_eq!(
                read.preparing_step,
                Some((index as u32 + 1, steps.len() as u32)),
                "stage {code}"
            );
        }

        // The last reported stage can linger after the first layer starts.
        print["layer_num"] = json!(1);
        let read = details(&print);
        assert_eq!(read.preparing, None);
        assert_eq!(read.preparing_step, None);
    }

    #[test]
    fn a_step_is_counted_among_the_planned_steps_only_while_it_is_named() {
        let planned = json!({"gcode_state": "PREPARE", "stg_cur": 1, "stg": [2, 1, 7, 13]});
        assert_eq!(preparing_step(&planned), Some((2, 4)));
        let unlisted = json!({"gcode_state": "PREPARE", "stg_cur": 1});
        assert_eq!(preparing_step(&unlisted), None, "no list, no count");
        let elsewhere = json!({"gcode_state": "PREPARE", "stg_cur": 1, "stg": [2, 7]});
        assert_eq!(preparing_step(&elsewhere), None, "a step not in the list");
        let printing =
            json!({"gcode_state": "RUNNING", "stg_cur": 0, "stg": [1, 0], "layer_num": 3});
        assert_eq!(preparing_step(&printing), None);
    }

    #[test]
    fn a_step_is_named_only_before_the_first_layer() {
        let prepare = json!({"gcode_state": "PREPARE", "stg_cur": 1});
        assert_eq!(preparing(&prepare), Some("Auto bed levelling"));
        let starting = json!({"gcode_state": "RUNNING", "stg_cur": 7, "layer_num": 0});
        assert_eq!(preparing(&starting), Some("Heating the nozzle"));
        let printing = json!({"gcode_state": "RUNNING", "stg_cur": 0, "layer_num": 0});
        assert_eq!(preparing(&printing), None, "stage 0 is printing");
        let later = json!({"gcode_state": "RUNNING", "stg_cur": 4, "layer_num": 12});
        assert_eq!(
            preparing(&later),
            None,
            "a filament change mid-print is not preparation"
        );
        assert_eq!(
            preparing(&json!({"gcode_state": "IDLE", "stg_cur": 1})),
            None
        );
    }
}
