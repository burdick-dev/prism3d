//! Jogging and homing a Bambu printer as Bambu Studio does (`DevAxisCtrl.cpp` and
//! `StatusPanel.cpp`). Arrows send the coordinate's own sign; Bambu Studio's flip of Y and Z on
//! bed-slinging printers belongs to its bed-shaped buttons, and it flips the G-code and
//! `xyz_ctrl` alike.

use serde_json::Value;
use serde_json::json;

use super::nozzle::current_extruder;
use super::nozzle::extruder_count;
use super::report;
use crate::numbers;
use crate::printers::motion::Refusal;
use crate::printers::motion::STEPS;
use crate::printers::protocol::Axis;
use crate::printers::protocol::ControlError;
use crate::printers::status::Motion;

/// `fun` bit 32: the printer homes with `back_to_center`.
const HOMES_BY_COMMAND: u64 = 1 << 32;
/// `fun` bit 38: the printer jogs with `xyz_ctrl`, by 1 or 10 mm.
const JOGS_BY_COMMAND: u64 = 1 << 38;
/// Bambu Studio's least nozzle temperature for extruding and retracting.
const EXTRUDE_FROM: f64 = 170.0;

fn has(report: &Value, bit: u64) -> bool {
    report::fun(report).is_some_and(|fun| fun & bit != 0)
}

/// What the jog controls need. `home_flag` bits 0 to 2 are X, Y, and Z homed; Bambu Studio
/// reads a flag of 0, or none, as all homed. Bambu printers do not report the toolhead's position.
pub(super) fn motion(report: &Value, nozzle: Option<f64>) -> Motion {
    let flag = report
        .pointer("/print/home_flag")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let homed = ['x', 'y', 'z']
        .iter()
        .enumerate()
        .filter(|(bit, _)| flag == 0 || (flag >> bit) & 1 == 1)
        .map(|(_, axis)| *axis)
        .collect();
    let steps = if has(report, JOGS_BY_COMMAND) {
        vec![1.0, 10.0]
    } else {
        STEPS.to_vec()
    };
    Motion {
        homed,
        can_extrude: nozzle.is_some_and(|temperature| temperature >= EXTRUDE_FROM),
        extrude_from: Some(EXTRUDE_FROM),
        steps,
        ..Motion::default()
    }
}

fn gcode(line: String) -> Value {
    json!({"print": {"sequence_id": "0", "command": "gcode_line", "param": line}})
}

/// One move. X, Y, and Z go by `xyz_ctrl` where the printer takes it, else as G-code with the
/// printer's soft limits switched on for the move. E goes by `set_extrusion_length` on the active
/// extruder on a printer with Bambu Studio's newer protocol, else as relative G-code.
pub(super) fn jog(report: &Value, axis: Axis, distance: f64) -> Result<Value, ControlError> {
    let letter = axis.gcode();
    if axis == Axis::E {
        if report::newer_protocol(report) {
            let device = report.pointer("/print/device").unwrap_or(&Value::Null);
            // The extruder whose temperature `motion` checked; unknown on a printer with two that
            // does not say which is active, where `motion` already refuses as cold.
            let index = match current_extruder(device) {
                Some(index) => index,
                None if extruder_count(device) == 0 => 0,
                None => return Err(ControlError::Motion(Refusal::Cold)),
            };
            let length = numbers::truncated::<i64>(distance).ok_or(ControlError::Unsupported)?;
            return Ok(json!({"print": {
                "sequence_id": "0", "command": "set_extrusion_length",
                "extruder_index": index, "length": length
            }}));
        }
        return Ok(gcode(format!("M83 \nG0 E{distance:.1} F900\n")));
    }
    if has(report, JOGS_BY_COMMAND) {
        let mode = match distance.abs() {
            1.0 => 0,
            10.0 => 1,
            _ => return Err(ControlError::Unsupported),
        };
        return Ok(json!({"print": {
            "sequence_id": "0", "command": "xyz_ctrl", "axis": letter.to_string(),
            "dir": if distance < 0.0 { -1 } else { 1 }, "mode": mode
        }}));
    }
    let speed = if axis == Axis::Z { 900 } else { 3000 };
    Ok(gcode(format!(
        "M211 S \nM211 X1 Y1 Z1\nM1002 push_ref_mode\nG91 \nG1 {letter}{distance:.1} F{speed}\nM1002 pop_ref_mode\nM211 R\n"
    )))
}

/// Homes every axis: `back_to_center` where the printer takes it, else `G28`.
pub(super) fn home(report: &Value) -> Value {
    if has(report, HOMES_BY_COMMAND) {
        return json!({"print": {"sequence_id": "0", "command": "back_to_center"}});
    }
    gcode("G28 \n".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `fun` as a printer sends it: hexadecimal, at the root.
    fn with_fun(bits: u64, print: Value) -> Value {
        json!({"fun": format!("{bits:X}"), "print": print})
    }

    #[test]
    fn home_flag_bits_say_which_axes_are_homed_and_a_flag_of_0_or_none_reads_as_all() {
        let homed = |flag: Value| motion(&json!({"print": {"home_flag": flag}}), None).homed;
        assert_eq!(homed(json!(0b011)), "xy");
        assert_eq!(homed(json!(0b100)), "z");
        assert_eq!(homed(json!(0)), "xyz");
        assert_eq!(motion(&json!({"print": {}}), None).homed, "xyz");
    }

    #[test]
    fn extruding_needs_170_degrees_on_the_active_nozzle() {
        let at = |temperature| motion(&json!({}), Some(temperature)).can_extrude;
        assert!(!at(169.9));
        assert!(at(170.0));
        assert!(!motion(&json!({}), None).can_extrude);
        assert_eq!(motion(&json!({}), None).extrude_from, Some(170.0));
    }

    #[test]
    fn a_printer_that_jogs_by_command_takes_1_and_10_mm_steps_and_others_any() {
        let by_command = with_fun(JOGS_BY_COMMAND, json!({}));
        assert_eq!(motion(&by_command, None).steps, [1.0, 10.0]);
        assert_eq!(motion(&json!({}), None).steps, [1.0, 10.0, 50.0]);
        assert_eq!(
            jog(&by_command, Axis::Y, -10.0).unwrap()["print"],
            json!({"sequence_id": "0", "command": "xyz_ctrl", "axis": "Y", "dir": -1, "mode": 1})
        );
        assert_eq!(
            jog(&by_command, Axis::Z, 1.0).unwrap()["print"]["mode"],
            json!(0)
        );
        assert_eq!(
            jog(&by_command, Axis::X, 50.0),
            Err(ControlError::Unsupported)
        );
    }

    #[test]
    fn other_printers_move_by_gcode_with_their_soft_limits_on() {
        assert_eq!(
            jog(&json!({}), Axis::X, -10.0).unwrap()["print"]["param"],
            "M211 S \nM211 X1 Y1 Z1\nM1002 push_ref_mode\nG91 \nG1 X-10.0 F3000\nM1002 pop_ref_mode\nM211 R\n"
        );
        assert_eq!(
            jog(&json!({}), Axis::Z, 1.0).unwrap()["print"]["param"],
            "M211 S \nM211 X1 Y1 Z1\nM1002 push_ref_mode\nG91 \nG1 Z1.0 F900\nM1002 pop_ref_mode\nM211 R\n"
        );
    }

    #[test]
    fn the_extruder_moves_by_command_on_the_newer_protocol_and_by_gcode_otherwise() {
        let newer = json!({"print": {"cfg": "0", "fun": "0", "aux": "0", "stat": "0",
            "device": {"extruder": {"state": 0x0010, "info": [{"id": 0}, {"id": 1}]}}}});
        assert_eq!(
            jog(&newer, Axis::E, -10.0).unwrap()["print"],
            json!({"sequence_id": "0", "command": "set_extrusion_length", "extruder_index": 1, "length": -10})
        );
        assert_eq!(
            jog(&json!({}), Axis::E, 10.0).unwrap()["print"]["param"],
            "M83 \nG0 E10.0 F900\n"
        );
    }

    #[test]
    fn a_printer_with_two_extruders_that_does_not_say_which_is_active_is_not_sent_an_e_move() {
        let unknown = json!({"print": {"cfg": "0", "fun": "0", "aux": "0", "stat": "0",
            "device": {"extruder": {"info": [{"id": 0}, {"id": 1}]}}}});
        assert!(matches!(
            jog(&unknown, Axis::E, 10.0),
            Err(ControlError::Motion(Refusal::Cold))
        ));
    }

    #[test]
    fn home_is_back_to_center_where_the_printer_takes_it_and_g28_otherwise() {
        assert_eq!(
            home(&with_fun(HOMES_BY_COMMAND, json!({})))["print"],
            json!({"sequence_id": "0", "command": "back_to_center"})
        );
        assert_eq!(home(&json!({}))["print"]["param"], "G28 \n");
    }
}
